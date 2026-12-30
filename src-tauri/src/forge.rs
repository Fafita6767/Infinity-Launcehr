//! Forge: ejecuta el instalador oficial y añade lo que indica su perfil.
use crate::{download::{self, safe, File}, modpack::Install};
use serde_json::Value;
use std::{fs, path::{Path, PathBuf}, process::Command};

async fn get(c: &reqwest::Client, url: &str) -> Result<String, String> {
    c.get(url).send().await.and_then(|r| r.error_for_status()).map_err(|e| format!("{url}: {e}"))?.text().await.map_err(|e| e.to_string())
}
/// Misma librería (y clasificador) aunque cambie la versión.
fn key(p: &Path) -> (PathBuf, String) {
    let version = p.parent();
    let artifact = version.and_then(Path::parent).map(Path::to_path_buf).unwrap_or_default();
    let prefix = format!("{}-{}", artifact.file_name().unwrap_or_default().to_string_lossy(), version.and_then(Path::file_name).unwrap_or_default().to_string_lossy());
    let classifier = p.file_stem().unwrap_or_default().to_string_lossy().replacen(&prefix, "", 1);
    (artifact, classifier)
}

pub async fn apply(c: &reqwest::Client, game: &Path, pack: &mut Install, java: &Path, wanted: &str) -> Result<(), String> {
    let mc = pack.version.clone();
    let forge = if wanted.is_empty() {
        let p: Value = serde_json::from_str(&get(c, "https://files.minecraftforge.net/net/minecraftforge/forge/promotions_slim.json").await?).map_err(|e| e.to_string())?;
        p["promos"][format!("{mc}-recommended")].as_str().or(p["promos"][format!("{mc}-latest")].as_str()).ok_or(format!("No hay Forge para {mc}"))?.to_string()
    } else { wanted.to_string() };
    if !forge.chars().all(|x| x.is_ascii_alphanumeric() || x == '.' || x == '-') { return Err("Versión de Forge no válida".into()); }
    let id = format!("{mc}-forge-{forge}");
    let profile = game.join("versions").join(&id).join(format!("{id}.json"));
    if !profile.is_file() {
        let url = format!("https://maven.minecraftforge.net/net/minecraftforge/forge/{mc}-{forge}/forge-{mc}-{forge}-installer.jar");
        let sha1 = get(c, &format!("{url}.sha1")).await?.trim().to_string();
        let jar = game.join("forge-installer.jar");
        download::ensure(c.clone(), File { url, sha1, dest: jar.clone() }).await?;
        let launcher = game.join("launcher_profiles.json"); // el instalador lo exige
        if !launcher.exists() { fs::write(&launcher, r#"{"profiles":{}}"#).map_err(|e| e.to_string())?; }
        let (java, game) = (java.with_file_name("java.exe"), game.to_path_buf());
        let status = tauri::async_runtime::spawn_blocking(move || Command::new(java).current_dir(&game).arg("-jar").arg(jar).arg("--installClient").arg(&game).status())
            .await.map_err(|e| e.to_string())?.map_err(|e| e.to_string())?;
        if !status.success() { return Err("El instalador de Forge falló".into()); }
    }
    let v: Value = serde_json::from_slice(&fs::read(&profile).map_err(|e| format!("Perfil de Forge: {e}"))?).map_err(|e| e.to_string())?;
    let libs = game.join("libraries");
    let mut added = Vec::new();
    for l in v["libraries"].as_array().into_iter().flatten() {
        if let Some(path) = l["downloads"]["artifact"]["path"].as_str() { added.push(safe(&libs, path)?); }
    }
    let keys: Vec<_> = added.iter().map(|p| key(p)).collect();
    pack.classpath.retain(|p| !keys.contains(&key(p)));
    // El último elemento era client.jar; Forge lo espera con el nombre del perfil.
    let client = pack.classpath.pop().ok_or("Classpath vacío")?;
    let renamed = game.join("versions").join(&id).join(format!("{id}.jar"));
    fs::copy(client, &renamed).map_err(|e| e.to_string())?;
    pack.classpath.extend(added);
    pack.classpath.push(renamed);

    let sep = if cfg!(windows) { ";" } else { ":" };
    let fill = |s: &str| s.replace("${library_directory}", &libs.to_string_lossy()).replace("${classpath_separator}", sep).replace("${version_name}", &id);
    let strings = |a: &Value| a.as_array().into_iter().flatten().filter_map(|x| x.as_str()).map(|x| fill(x)).collect::<Vec<String>>();
    pack.jvm_args = strings(&v["arguments"]["jvm"]);
    pack.game_args = strings(&v["arguments"]["game"]);
    // Forge antiguo (1.12 y anteriores) solo necesita su tweaker.
    if let Some(old) = v["minecraftArguments"].as_str() {
        let w: Vec<&str> = old.split_whitespace().collect();
        if let Some(i) = w.iter().position(|x| *x == "--tweakClass") { pack.game_args = w[i..].iter().take(2).map(|s| s.to_string()).collect(); }
    }
    pack.main_class = v["mainClass"].as_str().ok_or("Forge sin mainClass")?.to_string();
    Ok(())
}
