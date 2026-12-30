//! Skins (API oficial) y servidor de instancias.
use crate::auth::State;
use reqwest::{multipart, Method};
use serde_json::{json, Value};

/// Dirección del servidor de instancias; se fija al compilar con IL_SERVER (https en producción).
pub fn server() -> &'static str { option_env!("IL_SERVER").unwrap_or("http://127.0.0.1:8787") }
const SKINS: &str = "https://api.minecraftservices.com/minecraft/profile/skins";

async fn value(r: reqwest::RequestBuilder) -> Result<Value, String> {
    let res = r.send().await.map_err(|e| format!("Sin conexión: {e}"))?;
    let status = res.status();
    let v: Value = res.json().await.unwrap_or(Value::Null);
    if status.is_success() { return Ok(v); }
    Err(v["error"].as_str().or(v["errorMessage"].as_str()).map(String::from).unwrap_or(format!("Error {status}")))
}

#[tauri::command]
pub async fn skin_upload(png: Vec<u8>, slim: bool, state: tauri::State<'_, State>) -> Result<(), String> {
    // Cabecera PNG + ancho 64 y alto 32 o 64.
    let size = |i: usize| png.get(i..i + 4).map(|b| u32::from_be_bytes(b.try_into().unwrap()));
    if !png.starts_with(b"\x89PNG") || size(16) != Some(64) || !matches!(size(20), Some(32 | 64)) { return Err("La skin debe ser un PNG de 64x64 o 64x32".into()); }
    let (_, _, token) = state.premium()?;
    let file = multipart::Part::bytes(png).file_name("skin.png").mime_str("image/png").map_err(|e| e.to_string())?;
    let form = multipart::Form::new().text("variant", if slim { "slim" } else { "classic" }).part("file", file);
    value(reqwest::Client::new().post(SKINS).bearer_auth(token).multipart(form)).await.map(|_| ())
}
#[tauri::command]
pub async fn skin_reset(state: tauri::State<'_, State>) -> Result<(), String> {
    let (_, _, token) = state.premium()?;
    value(reqwest::Client::new().delete(format!("{SKINS}/active")).bearer_auth(token)).await.map(|_| ())
}

/// Demuestra la identidad con el "join" de Mojang y devuelve (token del servidor, es admin).
async fn session(state: &State) -> Result<(String, bool), String> {
    if let Some(s) = state.1.lock().unwrap().clone() { return Ok(s); }
    let (name, uuid, token) = state.premium()?;
    let http = reqwest::Client::new();
    let c = value(http.post(format!("{}/challenge", server()))).await?;
    value(http.post("https://sessionserver.mojang.com/session/minecraft/join")
        .json(&json!({ "accessToken": token, "selectedProfile": uuid, "serverId": c["serverId"] }))).await?;
    let v = value(http.post(format!("{}/verify", server())).json(&json!({ "username": name, "serverId": c["serverId"] }))).await?;
    let s = (v["token"].as_str().ok_or("Respuesta sin token")?.to_string(), v["admin"] == true);
    *state.1.lock().unwrap() = Some(s.clone());
    Ok(s)
}
pub async fn call(state: &State, method: Method, path: &str, body: Option<Value>, file: Option<Vec<u8>>) -> Result<Value, String> {
    let (token, _) = session(state).await?;
    let mut r = reqwest::Client::new().request(method, format!("{}/{path}", server())).bearer_auth(token);
    if let Some(b) = body { r = r.json(&b); }
    if let Some(f) = file { r = r.body(f); }
    let out = value(r).await;
    if out.as_ref().is_err_and(|e| e == "Sesión caducada") { *state.1.lock().unwrap() = None; }
    out
}
#[tauri::command]
pub async fn is_admin(state: tauri::State<'_, State>) -> Result<bool, String> { Ok(session(&state).await?.1) }
#[tauri::command]
pub async fn server_call(method: String, path: String, body: Option<Value>, file: Option<Vec<u8>>, state: tauri::State<'_, State>) -> Result<Value, String> {
    let method = Method::from_bytes(method.as_bytes()).map_err(|e| e.to_string())?;
    let claim = path == "admin-claim";
    let out = call(&state, method, &path, body, file).await;
    // Tras canjear el código de admin se pide una sesión nueva con el rol actualizado.
    if claim && out.is_ok() { *state.1.lock().unwrap() = None; }
    out
}
#[tauri::command]
pub fn server_url() -> &'static str { server() }
#[tauri::command]
pub fn open_link(url: String) -> Result<(), String> {
    if !url.starts_with("https://") { return Err("Solo enlaces https".into()); }
    tauri_plugin_opener::open_url(url, None::<&str>).map_err(|e| e.to_string())
}
#[tauri::command]
pub async fn skin_url(state: tauri::State<'_, State>) -> Result<Option<String>, String> {
    let (_, _, token) = state.premium()?;
    let p = value(reqwest::Client::new().get("https://api.minecraftservices.com/minecraft/profile").bearer_auth(token)).await?;
    Ok(p["skins"].as_array().and_then(|s| s.iter().find(|s| s["state"] == "ACTIVE")).and_then(|s| s["url"].as_str()).map(|u| u.replacen("http://", "https://", 1)))
}
