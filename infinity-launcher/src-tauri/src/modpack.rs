//! Instala el modpack incluido en el programa: Minecraft + Fabric + mods.
use crate::download::{safe, File};
use serde_json::Value;
use std::{collections::HashSet, fs, io::{Cursor, Read}, path::{Path, PathBuf}};

const PACK: &[u8] = include_bytes!("../modpack.mrpack");

pub struct Install { pub files: Vec<File>, pub classpath: Vec<PathBuf>, pub main_class: String, pub version: String, pub asset_index: String, pub java: u64, pub jvm_args: Vec<String>, pub game_args: Vec<String> }

fn text(v: &Value) -> Result<String, String> { v.as_str().map(String::from).ok_or("Metadatos incompletos".into()) }
async fn get(c: &reqwest::Client, url: &str) -> Result<String, String> {
    c.get(url).send().await.and_then(|r| r.error_for_status()).map_err(|e| format!("{url}: {e}"))?.text().await.map_err(|e| e.to_string())
}
async fn json(c: &reqwest::Client, url: &str) -> Result<Value, String> { serde_json::from_str(&get(c, url).await?).map_err(|e| e.to_string()) }

fn allowed(lib: &Value) -> bool {
    let os = match std::env::consts::OS { "macos" => "osx", o => o };
    let Some(rules) = lib["rules"].as_array() else { return true };
    rules.iter().fold(false, |ok, r| if r["os"]["name"].as_str().map_or(true, |n| n == os) { r["action"] == "allow" } else { ok })
}

/// Copia mods propios y configuración; al cambiar de versión retira los mods antiguos.
fn extract(game: &Path, pack_version: &str) -> Result<(), String> {
    let marker = game.join(".modpack-version");
    if fs::read_to_string(&marker).is_ok_and(|v| v == pack_version) { return Ok(()); }
    let _ = fs::remove_dir_all(game.join("mods"));
    let mut zip = zip::ZipArchive::new(Cursor::new(PACK)).map_err(|e| e.to_string())?;
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).map_err(|e| e.to_string())?;
        let Some(rel) = entry.name().strip_prefix("overrides/").or_else(|| entry.name().strip_prefix("client-overrides/")).map(String::from) else { continue };
        if entry.is_dir() || rel.is_empty() { continue; }
        let dest = safe(game, &rel)?;
        if rel == "options.txt" && dest.exists() { continue; } // no pisar los controles del jugador
        fs::create_dir_all(dest.parent().unwrap()).map_err(|e| e.to_string())?;
        let mut data = Vec::new();
        entry.read_to_end(&mut data).map_err(|e| e.to_string())?;
        fs::write(dest, data).map_err(|e| e.to_string())?;
    }
    fs::write(marker, pack_version).map_err(|e| e.to_string())
}

pub async fn prepare(c: &reqwest::Client, game: &Path, remote: Option<&Value>) -> Result<Install, String> {
    fs::create_dir_all(game).map_err(|e| e.to_string())?;
    let (version, loader, mut files) = match remote {
        Some(pack) => {
            let version = text(&pack["version"])?;
            let wanted = pack["loaderVersion"].as_str().unwrap_or("");
            let loader = if pack["loader"] == "Forge" { None }
                else if !wanted.is_empty() { Some(wanted.to_string()) }
                else { Some(text(&json(c, &format!("https://meta.fabricmc.net/v2/versions/loader/{version}")).await?[0]["loader"]["version"])?) };
            (version, loader, Vec::new())
        }
        None => {
    let mut zip = zip::ZipArchive::new(Cursor::new(PACK)).map_err(|e| e.to_string())?;
    let index: Value = serde_json::from_reader(zip.by_name("modrinth.index.json").map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    let version = text(&index["dependencies"]["minecraft"])?;
    let loader = text(&index["dependencies"]["fabric-loader"])?;
    extract(game, &text(&index["versionId"])?)?;
    let mut files = Vec::new();
    for m in index["files"].as_array().into_iter().flatten() {
        if m["env"]["client"] == "unsupported" { continue; }
        files.push(File { url: text(&m["downloads"][0])?, sha1: text(&m["hashes"]["sha1"])?, dest: safe(game, &text(&m["path"])?)? });
    }
            (version, Some(loader), files)
        }
    };

    let manifest = json(c, "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json").await?;
    let entry = manifest["versions"].as_array().and_then(|v| v.iter().find(|v| v["id"] == version.as_str())).ok_or("Versión no encontrada")?;
    let mc = json(c, &text(&entry["url"])?).await?;
    let libs = game.join("libraries");
    let mut classpath = Vec::new();
    let mut seen = HashSet::new();

    // Fabric primero: sus librerías tienen prioridad.
    let fabric = match &loader {
        Some(l) => json(c, &format!("https://meta.fabricmc.net/v2/versions/loader/{version}/{l}/profile/json")).await?,
        None => Value::Null,
    };
    for l in fabric["libraries"].as_array().into_iter().flatten() {
        let name = text(&l["name"])?;
        let p: Vec<&str> = name.split(':').collect();
        if p.len() != 3 { return Err(format!("Librería desconocida: {name}")); }
        let path = format!("{}/{}/{}/{}-{}.jar", p[0].replace('.', "/"), p[1], p[2], p[1], p[2]);
        let url = format!("{}{path}", text(&l["url"])?);
        let sha1 = match l["sha1"].as_str() { Some(s) => s.into(), None => get(c, &format!("{url}.sha1")).await?.trim().to_string() };
        let dest = safe(&libs, &path)?;
        seen.insert(format!("{}:{}", p[0], p[1]));
        classpath.push(dest.clone());
        files.push(File { url, sha1, dest });
    }
    for l in mc["libraries"].as_array().into_iter().flatten().filter(|l| allowed(l)) {
        let p: Vec<&str> = l["name"].as_str().unwrap_or("").split(':').collect();
        if p.len() == 3 && seen.contains(&format!("{}:{}", p[0], p[1])) { continue; }
        let a = &l["downloads"]["artifact"];
        let dest = safe(&libs, &text(&a["path"])?)?;
        classpath.push(dest.clone());
        files.push(File { url: text(&a["url"])?, sha1: text(&a["sha1"])?, dest });
    }
    let client = &mc["downloads"]["client"];
    let jar = game.join("versions").join(&version).join("client.jar");
    classpath.push(jar.clone());
    files.push(File { url: text(&client["url"])?, sha1: text(&client["sha1"])?, dest: jar });

    let asset_index = text(&mc["assetIndex"]["id"])?;
    let raw = get(c, &text(&mc["assetIndex"]["url"])?).await?;
    let dir = game.join("assets").join("indexes");
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    fs::write(safe(&dir, &format!("{asset_index}.json"))?, &raw).map_err(|e| e.to_string())?;
    let assets: Value = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
    let mut hashes = HashSet::new();
    for o in assets["objects"].as_object().into_iter().flat_map(|o| o.values()) {
        let h = text(&o["hash"])?;
        if h.len() != 40 || !h.bytes().all(|b| b.is_ascii_hexdigit()) || !hashes.insert(h.clone()) { continue; }
        let path = format!("{}/{h}", &h[..2]);
        files.push(File { url: format!("https://resources.download.minecraft.net/{path}"), dest: game.join("assets/objects").join(path), sha1: h });
    }
    Ok(Install { files, classpath, main_class: text(fabric.get("mainClass").unwrap_or(&mc["mainClass"]))?, jvm_args: Vec::new(), game_args: Vec::new(), version, asset_index, java: mc["javaVersion"]["majorVersion"].as_u64().unwrap_or(8) })
}
