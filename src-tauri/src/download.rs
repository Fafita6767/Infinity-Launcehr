use sha1::{Digest, Sha1};
use std::{fs, path::{Component, Path, PathBuf}};
use tokio::task::JoinSet;

pub struct File { pub url: String, pub sha1: String, pub dest: PathBuf }
fn hash(bytes: &[u8]) -> String { Sha1::digest(bytes).iter().map(|b| format!("{b:02x}")).collect() }

/// Une rutas que vienen de la red sin permitir salir de la carpeta base.
pub fn safe(base: &Path, rel: &str) -> Result<PathBuf, String> {
    if !Path::new(rel).components().all(|c| matches!(c, Component::Normal(_))) { return Err(format!("Ruta no permitida: {rel}")); }
    Ok(base.join(rel))
}

/// Descarga solo si falta o está dañado; nunca guarda un archivo cuyo SHA-1 no coincida.
pub async fn ensure(client: reqwest::Client, f: File) -> Result<(), String> {
    if fs::read(&f.dest).is_ok_and(|b| hash(&b) == f.sha1) { return Ok(()); }
    if !f.url.starts_with("https://") && !f.url.starts_with("http://127.0.0.1:") { return Err("Solo se admite HTTPS".into()); }
    let bytes = client.get(&f.url).send().await.and_then(|r| r.error_for_status()).map_err(|e| e.to_string())?
        .bytes().await.map_err(|e| e.to_string())?;
    if hash(&bytes) != f.sha1 { return Err(format!("Integridad fallida: {}", f.url)); }
    if let Some(p) = f.dest.parent() { fs::create_dir_all(p).map_err(|e| e.to_string())?; }
    let tmp = f.dest.with_extension("part");
    fs::write(&tmp, &bytes).map_err(|e| e.to_string())?;
    fs::rename(tmp, f.dest).map_err(|e| e.to_string())
}

/// Hasta 16 descargas a la vez.
pub async fn all(client: &reqwest::Client, files: Vec<File>, progress: impl Fn(usize)) -> Result<(), String> {
    let total = files.len().max(1);
    let mut queue = files.into_iter();
    let mut set = JoinSet::new();
    let mut done = 0;
    loop {
        while set.len() < 16 { let Some(f) = queue.next() else { break }; set.spawn(ensure(client.clone(), f)); }
        let Some(result) = set.join_next().await else { return Ok(()) };
        result.map_err(|e| e.to_string())??;
        done += 1;
        progress(done * 100 / total);
    }
}
