//! Importar .zip/.mrpack (admin), sincronizar configuraciones, reparar y actualizar.
use crate::{auth::State, download::{self, safe, File}, instances, online};
use reqwest::Method;
use serde_json::Value;
use sha1::{Digest, Sha1};
use std::{collections::HashMap, fs, io::{Cursor, Read}, path::Path};
use tauri::Emitter;

pub fn step(app: &tauri::AppHandle, text: impl Into<String>) { let _ = app.emit("step", text.into()); }
fn e<T: std::fmt::Display>(x: T) -> String { x.to_string() }
const ROOTS: [&str; 7] = ["mods/", "config/", "defaultconfigs/", "kubejs/", "scripts/", "resourcepacks/", "shaderpacks/"];
fn allowed(p: &str) -> bool { p == "options.txt" || p == "servers.dat" || ROOTS.iter().any(|r| p.starts_with(r)) }
fn encode(s: &str) -> String { s.bytes().map(|b| if b.is_ascii_alphanumeric() || b".-_".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect() }

#[tauri::command]
pub async fn import_zip(app: tauri::AppHandle, request: tauri::ipc::Request<'_>, state: tauri::State<'_, State>) -> Result<(), String> {
    let id = request.headers().get("id").and_then(|v| v.to_str().ok()).ok_or("Falta la instancia")?.to_string();
    let tauri::ipc::InvokeBody::Raw(raw) = request.body() else { return Err("Archivo no válido".into()) };
    let (mut entries, index) = {
        let mut zip = zip::ZipArchive::new(Cursor::new(raw)).map_err(e)?;
        let (mut out, mut index, mut total) = (Vec::new(), Value::Null, 0u64);
        for i in 0..zip.len() {
            let mut f = zip.by_index(i).map_err(e)?;
            if f.is_dir() { continue; }
            total += f.size();
            if total > 600_000_000 { return Err("El paquete supera los 600 MB".into()); }
            let mut name = f.name().to_string();
            for p in ["overrides/", "client-overrides/", ".minecraft/"] { if let Some(r) = name.strip_prefix(p) { name = r.to_string(); } }
            if name == "modrinth.index.json" { index = serde_json::from_reader(&mut f).map_err(e)?; continue; }
            if !allowed(&name) { continue; }
            let mut data = Vec::new();
            f.read_to_end(&mut data).map_err(e)?;
            out.push((name, data));
        }
        (out, index)
    };
    let http = reqwest::Client::new();
    for m in index["files"].as_array().into_iter().flatten() {
        let (Some(path), Some(url), Some(sha1)) = (m["path"].as_str(), m["downloads"][0].as_str(), m["hashes"]["sha1"].as_str()) else { continue };
        if m["env"]["client"] == "unsupported" || !allowed(path) || !url.starts_with("https://") { continue; }
        step(&app, format!("Descargando {path}"));
        let data = http.get(url).send().await.and_then(|r| r.error_for_status()).map_err(e)?.bytes().await.map_err(e)?;
        if Sha1::digest(&data).iter().map(|b| format!("{b:02x}")).collect::<String>() != sha1 { return Err(format!("Integridad fallida: {path}")); }
        entries.push((path.to_string(), data.to_vec()));
    }
    if entries.is_empty() { return Err("No encontré mods ni configuraciones (los zip de CurseForge con manifest.json no se admiten)".into()); }
    online::call(&state, Method::DELETE, &format!("instances/{id}/content"), None, None).await?;
    let n = entries.len();
    for (i, (path, data)) in entries.into_iter().enumerate() {
        step(&app, format!("Subiendo {}/{n}: {path}", i + 1));
        let url = match path.strip_prefix("mods/").filter(|m| !m.contains('/') && m.ends_with(".jar")) {
            Some(m) => format!("instances/{id}/mods/{}", encode(m)),
            None => format!("instances/{id}/files/{}", encode(&path)),
        };
        online::call(&state, Method::PUT, &url, None, Some(data)).await?;
    }
    Ok(())
}

/// Aplica lo que cambió en el servidor sin pisar los ajustes del jugador en cada arranque.
pub async fn sync_files(c: &reqwest::Client, game: &Path, pack: &Value) -> Result<(), String> {
    let record = game.join(".applied.json");
    let old: HashMap<String, String> = fs::read(&record).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    let mut new = HashMap::new();
    for f in pack["files"].as_array().into_iter().flatten() {
        let (Some(path), Some(sha1)) = (f["path"].as_str(), f["sha1"].as_str()) else { continue };
        if !allowed(path) || sha1.len() != 40 || !sha1.bytes().all(|b| b.is_ascii_hexdigit()) { continue; }
        let dest = safe(game, path)?;
        let keep = dest.exists() && (path == "options.txt" || path == "servers.dat" || old.get(path).is_some_and(|h| h == sha1));
        if !keep { download::ensure(c.clone(), File { url: format!("{}/files/{sha1}", online::server()), sha1: sha1.into(), dest }).await?; }
        new.insert(path.to_string(), sha1.to_string());
    }
    for path in old.keys().filter(|p| !new.contains_key(*p) && allowed(p) && *p != "options.txt") { if let Ok(d) = safe(game, path) { let _ = fs::remove_file(d); } }
    fs::write(record, serde_json::to_vec(&new).map_err(e)?).map_err(e)
}

/// Borra lo descargado, nunca los mundos ni las configuraciones.
#[tauri::command]
pub fn repair(app: tauri::AppHandle, id: String) -> Result<(), String> {
    let root = instances::dir(&app, &id)?;
    for d in ["mods", ".cache", "versions", "libraries", "natives", "assets/indexes"] { let _ = fs::remove_dir_all(root.join(d)); }
    for f in [".applied.json", ".modpack-version"] { let _ = fs::remove_file(root.join(f)); }
    Ok(())
}

#[tauri::command]
pub async fn update(app: tauri::AppHandle) -> Result<(), String> {
    use tauri_plugin_updater::UpdaterExt;
    if option_env!("IL_UPDATE").is_none() { return Ok(()); }
    let Some(new) = app.updater().map_err(e)?.check().await.map_err(e)? else { return Ok(()) };
    let (handle, mut got) = (app.clone(), 0u64);
    new.download_and_install(move |chunk, total| {
        got += chunk as u64;
        step(&handle, format!("Actualizando {}%", got * 100 / total.unwrap_or(got).max(1)));
    }, || {}).await.map_err(e)?;
    app.restart()
}

/// Abre el desinstalador que crea NSIS junto al programa.
#[tauri::command]
pub fn uninstall(app: tauri::AppHandle, state: tauri::State<'_, State>) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(e)?;
    let tool = exe.parent().map(|d| d.join("uninstall.exe")).filter(|p| p.is_file()).ok_or("No encontré el desinstalador; usa Configuración > Aplicaciones de Windows")?;
    std::process::Command::new(tool).spawn().map_err(e)?;
    crate::auth::forget_microsoft();
    crate::auth::logout(app.clone(), state);
    app.exit(0);
    Ok(())
}
