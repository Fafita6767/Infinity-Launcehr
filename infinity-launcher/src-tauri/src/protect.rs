//! Mods cifrados en disco (AES-256-GCM). Solo se descifran mientras el juego está abierto.
use aes_gcm::{aead::{Aead, AeadCore, KeyInit, OsRng}, Aes256Gcm, Nonce};
use serde_json::Value;
use sha1::{Digest, Sha1};
use std::{fs, path::Path};

/// Clave propia de cada PC, guardada en el Administrador de credenciales.
fn cipher() -> Result<Aes256Gcm, String> {
    let entry = keyring::Entry::new("InfinityLauncher", "mods").map_err(|e| e.to_string())?;
    let key = match entry.get_secret() {
        Ok(k) if k.len() == 32 => k,
        _ => { let k = Aes256Gcm::generate_key(OsRng).to_vec(); entry.set_secret(&k).map_err(|e| e.to_string())?; k }
    };
    Aes256Gcm::new_from_slice(&key).map_err(|e| e.to_string())
}
fn hash(b: &[u8]) -> String { Sha1::digest(b).iter().map(|x| format!("{x:02x}")).collect() }
/// (nombre, sha1) de cada mod; el sha1 se valida porque forma parte de rutas.
fn mods(pack: &Value) -> Result<Vec<(&str, &str)>, String> {
    pack["mods"].as_array().into_iter().flatten().map(|m| match (m["name"].as_str(), m["sha1"].as_str()) {
        (Some(n), Some(h)) if h.len() == 40 && h.bytes().all(|b| b.is_ascii_hexdigit()) => Ok((n, h)),
        _ => Err("Lista de mods no válida".to_string()),
    }).collect()
}
/// Descarga lo que falte y lo guarda ya cifrado.
pub async fn sync(app: &tauri::AppHandle, client: &reqwest::Client, game: &Path, pack: &Value) -> Result<(), String> {
    let vault = game.join(".cache");
    fs::create_dir_all(&vault).map_err(|e| e.to_string())?;
    hide(&vault);
    let c = cipher()?;
    let list = mods(pack)?;
    // Fuera lo que ya no está en la instancia; solo se descarga lo nuevo o cambiado.
    for e in fs::read_dir(&vault).into_iter().flatten().flatten() {
        if !list.iter().any(|(_, h)| e.file_name().to_str() == Some(h)) { let _ = fs::remove_file(e.path()); }
    }
    let list: Vec<_> = list.into_iter().filter(|(_, h)| !vault.join(h).is_file()).collect();
    let n = list.len();
    for (i, (name, sha1)) in list.into_iter().enumerate() {
        crate::content::step(app, format!("Actualizando mods {}/{n}: {name}", i + 1));
        let dest = vault.join(sha1);
        if dest.is_file() { continue; }
        let url = format!("{}/files/{sha1}", crate::online::server());
        let data = client.get(url).send().await.and_then(|r| r.error_for_status()).map_err(|e| format!("{name}: {e}"))?.bytes().await.map_err(|e| e.to_string())?;
        if hash(&data) != sha1 { return Err(format!("Integridad fallida: {name}")); }
        let nonce = Aes256Gcm::generate_nonce(&mut OsRng);
        let mut out = nonce.to_vec();
        out.extend(c.encrypt(&nonce, data.as_ref()).map_err(|_| "No se pudo cifrar")?);
        fs::write(dest, out).map_err(|e| e.to_string())?;
    }
    Ok(())
}
/// Atributo oculto de Windows.
fn hide(path: &Path) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new("attrib").arg("+h").arg(path).creation_flags(0x0800_0000).status();
    }
    #[cfg(not(windows))]
    let _ = path;
}
pub fn wipe(game: &Path) { let _ = fs::remove_dir_all(game.join("mods")); }
pub fn unlock(game: &Path, pack: &Value) -> Result<(), String> {
    wipe(game);
    let dir = game.join("mods");
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    hide(&dir);
    let c = cipher()?;
    for (name, sha1) in mods(pack)? {
        let file = game.join(".cache").join(sha1);
        let raw = fs::read(&file).map_err(|e| e.to_string())?;
        let data = raw.get(12..).and_then(|body| c.decrypt(Nonce::from_slice(&raw[..12]), body).ok());
        let Some(data) = data else { let _ = fs::remove_file(file); return Err(format!("{name} estaba dañado; vuelve a darle a Jugar")) };
        fs::write(crate::download::safe(&dir, name)?, data).map_err(|e| e.to_string())?;
    }
    Ok(())
}
/// Al abrir el launcher: borra mods descifrados que quedaran tras un cierre inesperado.
pub fn clean_all(data: &Path) {
    for e in fs::read_dir(data.join("instances")).into_iter().flatten().flatten() {
        if e.file_name().to_string_lossy().starts_with("srv-") { wipe(&e.path()); }
    }
}
