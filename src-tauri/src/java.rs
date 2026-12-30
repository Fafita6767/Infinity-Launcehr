use std::{env, fs, path::PathBuf};

#[tauri::command]
pub fn detect_java() -> Vec<String> {
    let exe = if cfg!(windows) { "javaw.exe" } else { "java" };
    let mut found: Vec<PathBuf> = env::var_os("JAVA_HOME").map(|h| PathBuf::from(h).join("bin").join(exe)).into_iter().collect();
    for root in ["C:\\Program Files\\Java", "C:\\Program Files\\Eclipse Adoptium", "/usr/lib/jvm"] {
        if let Ok(dirs) = fs::read_dir(root) { found.extend(dirs.flatten().map(|d| d.path().join("bin").join(exe))); }
    }
    found.retain(|p| p.is_file());
    found.sort();
    found.dedup();
    found.into_iter().map(|p| p.display().to_string()).collect()
}

/// Devuelve un Java de la versión pedida; si no está, lo descarga (Eclipse Temurin) y verifica su SHA-256.
pub async fn ensure(app: &tauri::AppHandle, client: &reqwest::Client, data: &std::path::Path, major: u64) -> Result<std::path::PathBuf, String> {
    use sha2::{Digest, Sha256};
    let dir = data.join("runtime").join(format!("java-{major}"));
    let find = || std::fs::read_dir(&dir).ok()?.flatten().map(|e| e.path().join("bin").join("javaw.exe")).find(|p| p.is_file());
    if let Some(java) = find() { return Ok(java); }
    let err = |e: reqwest::Error| format!("No se pudo descargar Java {major}: {e}");
    let api = format!("https://api.adoptium.net/v3/assets/latest/{major}/hotspot?architecture=x64&image_type=jre&os=windows");
    let info: serde_json::Value = client.get(api).send().await.map_err(err)?.error_for_status().map_err(err)?.json().await.map_err(err)?;
    let package = &info[0]["binary"]["package"];
    let link = package["link"].as_str().ok_or(format!("No hay Java {major} para Windows"))?;
    let mut res = client.get(link).send().await.map_err(err)?.error_for_status().map_err(err)?;
    let total = res.content_length().unwrap_or(0);
    let (mut bytes, mut last) = (Vec::new(), u64::MAX);
    while let Some(chunk) = res.chunk().await.map_err(err)? {
        bytes.extend_from_slice(&chunk);
        let pct = bytes.len() as u64 * 100 / total.max(1);
        if pct != last { last = pct; crate::content::step(app, format!("Descargando Java {major}: {pct}%")); }
    }
    let hash: String = Sha256::digest(&bytes).iter().map(|b| format!("{b:02x}")).collect();
    if package["checksum"].as_str() != Some(hash.as_str()) { return Err("La descarga de Java está dañada".into()); }
    let _ = std::fs::remove_dir_all(&dir); // restos de un intento interrumpido
    let tmp = dir.with_extension("tmp");
    let _ = std::fs::remove_dir_all(&tmp);
    zip::ZipArchive::new(std::io::Cursor::new(bytes)).and_then(|mut z| z.extract(&tmp)).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &dir).map_err(|e| e.to_string())?;
    find().ok_or("El paquete de Java no contiene javaw.exe".into())
}
