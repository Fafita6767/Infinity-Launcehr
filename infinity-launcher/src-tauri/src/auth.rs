//! Cuentas. Premium: código de dispositivo -> Xbox Live -> XSTS -> Minecraft.
//! No Premium: perfil local con nombre propio, sin token y sin hablar con Microsoft ni Mojang.
use md5::{Digest, Md5};
use serde::Serialize;
use serde_json::{json, Value};
use std::{fs, path::PathBuf, sync::{atomic::{AtomicU64, Ordering}, Mutex}, time::Duration};
use tauri::Manager;

/// Compila con IL_CLIENT_ID = "Id. de aplicación (cliente)" de tu app de Azure. No uses el de otro launcher.
const CLIENT_ID: &str = match option_env!("IL_CLIENT_ID") { Some(id) => id, None => "" };
const OAUTH: &str = "https://login.microsoftonline.com/consumers/oauth2/v2.0";

/// Solo vive en memoria. La interfaz nunca recibe el token. Sin token = No Premium.
pub struct Session { pub name: String, pub uuid: String, pub token: Option<String> }
/// Sesión de juego, sesión del servidor de instancias e intento de inicio de sesión vigente.
#[derive(Default)]
pub struct State(pub Mutex<Option<Session>>, pub Mutex<Option<(String, bool)>>, AtomicU64);
impl State {
    /// Cambia de cuenta. La sesión del servidor de la cuenta anterior nunca se reutiliza.
    fn replace(&self, session: Option<Session>) {
        let mut current = self.0.lock().unwrap();
        *self.1.lock().unwrap() = None;
        *current = session;
    }
    /// (nombre, uuid, token) para lo que exige una cuenta verificada: skins y servidor de instancias.
    pub fn premium(&self) -> Result<(String, String, String), String> {
        let current = self.0.lock().unwrap();
        let s = current.as_ref().ok_or("Inicia sesión")?;
        let token = s.token.clone().ok_or("Esta función requiere una cuenta Premium (Microsoft)")?;
        Ok((s.name.clone(), s.uuid.clone(), token))
    }
    pub fn is_offline(&self) -> bool { self.0.lock().unwrap().as_ref().is_some_and(|s| s.token.is_none()) }
}
#[derive(Serialize)]
pub struct User { name: String, offline: bool }
#[derive(Serialize)]
pub struct Code { user_code: String, device_code: String, interval: u64, attempt: u64 }

fn vault() -> Result<keyring::Entry, String> { keyring::Entry::new("InfinityLauncher", "microsoft").map_err(|e| e.to_string()) }
fn text(v: &Value, key: &str) -> Result<String, String> { v[key].as_str().map(String::from).ok_or(format!("Respuesta sin '{key}'")) }

async fn read(r: reqwest::RequestBuilder) -> Result<(u16, Value), String> {
    let res = r.header("Accept", "application/json").send().await.map_err(|e| e.to_string())?;
    let status = res.status().as_u16();
    Ok((status, res.json().await.unwrap_or(Value::Null)))
}
async fn ok(r: reqwest::RequestBuilder, step: &str) -> Result<Value, String> {
    let (status, v) = read(r).await?;
    if status < 300 { return Ok(v); }
    Err(match (step, status) {
        ("Minecraft", 403) => "Mojang aún no ha aprobado tu aplicación (aka.ms/mce-reviewappid).".into(),
        ("Perfil", 404) => "Esta cuenta no tiene Minecraft: Java Edition.".into(),
        ("XSTS", 401) => format!("Xbox rechazó la cuenta (XErr {}). Revisa que tenga perfil de Xbox.", v["XErr"]),
        _ => format!("{step}: error {status}. {}", v["error_description"].as_str().and_then(|d| d.lines().next()).unwrap_or("")),
    })
}

/// Nombres que aceptan el juego y los servidores: 3 a 16 letras, números o _.
fn valid_name(name: &str) -> bool { (3..=16).contains(&name.len()) && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') }
/// Mismo UUID que asigna un servidor con online-mode=false (UUID v3 de "OfflinePlayer:nombre"),
/// así el jugador conserva su inventario y progreso. Sin guiones, como el de Mojang.
fn offline_uuid(name: &str) -> String {
    let mut h: [u8; 16] = Md5::digest(format!("OfflinePlayer:{name}").as_bytes()).into();
    h[6] = (h[6] & 0x0f) | 0x30;
    h[8] = (h[8] & 0x3f) | 0x80;
    h.iter().map(|b| format!("{b:02x}")).collect()
}
/// Recuerda el perfil No Premium. No es un secreto: solo guarda el nombre.
fn offline_file(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    Ok(app.path().app_data_dir().map_err(|e| e.to_string())?.join("offline-profile.txt"))
}
const PROFILES: &str = "https://api.mojang.com/users/profiles/minecraft";
/// Mojang responde 200 si el nombre pertenece a una cuenta y 204 o 404 si está libre.
fn name_is_free(status: u16) -> Result<(), String> {
    match status {
        204 | 404 => Ok(()),
        200 => Err("Ese nombre pertenece a una cuenta Premium. Elige otro".into()),
        _ => Err(format!("Mojang no permitió comprobar el nombre (error {status}). Inténtalo en unos minutos")),
    }
}
/// Si no se puede comprobar, no se admite el nombre. Solo se llama con nombres ya validados.
async fn check_name(name: &str) -> Result<(), String> {
    let res = reqwest::Client::new().get(format!("{PROFILES}/{name}")).timeout(Duration::from_secs(10)).send().await
        .map_err(|_| "No se pudo comprobar el nombre: revisa tu conexión a internet")?;
    name_is_free(res.status().as_u16())
}
fn offline_session(name: &str) -> Session { Session { name: name.into(), uuid: offline_uuid(name), token: None } }

/// Convierte el token de Microsoft en una sesión de Minecraft.
async fn minecraft(ms: &Value, app: &tauri::AppHandle, state: &State, attempt: u64) -> Result<String, String> {
    let http = reqwest::Client::new();
    let xbl = ok(http.post("https://user.auth.xboxlive.com/user/authenticate").json(&json!({
        "Properties": { "AuthMethod": "RPS", "SiteName": "user.auth.xboxlive.com", "RpsTicket": format!("d={}", text(ms, "access_token")?) },
        "RelyingParty": "http://auth.xboxlive.com", "TokenType": "JWT" })), "Xbox Live").await?;
    let xsts = ok(http.post("https://xsts.auth.xboxlive.com/xsts/authorize").json(&json!({
        "Properties": { "SandboxId": "RETAIL", "UserTokens": [text(&xbl, "Token")?] },
        "RelyingParty": "rp://api.minecraftservices.com/", "TokenType": "JWT" })), "XSTS").await?;
    let uhs = text(&xsts["DisplayClaims"]["xui"][0], "uhs")?;
    let mc = ok(http.post("https://api.minecraftservices.com/authentication/login_with_xbox")
        .json(&json!({ "identityToken": format!("XBL3.0 x={uhs};{}", text(&xsts, "Token")?) })), "Minecraft").await?;
    let token = text(&mc, "access_token")?;
    let profile = ok(http.get("https://api.minecraftservices.com/minecraft/profile").bearer_auth(&token), "Perfil").await?;
    let name = text(&profile, "name")?;
    let uuid = text(&profile, "id")?;
    // Si mientras tanto se eligió otra cuenta, este inicio de sesión ya no vale.
    if state.2.load(Ordering::SeqCst) != attempt { return Err("Inicio de sesión cancelado".into()); }
    state.replace(Some(Session { name: name.clone(), uuid, token: Some(token) }));
    let _ = fs::remove_file(offline_file(app)?);
    // set_secret guarda bytes: el Administrador de credenciales limita el tamaño.
    if let Some(refresh) = ms["refresh_token"].as_str() {
        if let Err(e) = vault()?.set_secret(refresh.as_bytes()) { eprintln!("No se pudo recordar la sesión: {e}"); }
    }
    Ok(name)
}

#[tauri::command]
pub async fn login_start(state: tauri::State<'_, State>) -> Result<Code, String> {
    if CLIENT_ID.is_empty() { return Err("Falta el Client ID de Azure: compila con la variable IL_CLIENT_ID".into()); }
    let attempt = state.2.fetch_add(1, Ordering::SeqCst) + 1;
    let v = ok(reqwest::Client::new().post(format!("{OAUTH}/devicecode"))
        .form(&[("client_id", CLIENT_ID), ("scope", "XboxLive.signin offline_access")]), "Microsoft (revisa el Client ID y que permita flujos de cliente público)").await?;
    // URL fija: no abrimos direcciones que lleguen por la red.
    let _ = tauri_plugin_opener::open_url("https://www.microsoft.com/link", None::<&str>);
    Ok(Code { user_code: text(&v, "user_code")?, device_code: text(&v, "device_code")?, interval: v["interval"].as_u64().unwrap_or(5), attempt })
}

#[tauri::command]
pub async fn login_wait(app: tauri::AppHandle, device_code: String, interval: u64, attempt: u64, state: tauri::State<'_, State>) -> Result<String, String> {
    let mut wait = interval.max(5);
    for _ in 0..180 {
        tokio::time::sleep(Duration::from_secs(wait)).await;
        if state.2.load(Ordering::SeqCst) != attempt { return Err("Inicio de sesión cancelado".into()); }
        let (status, v) = read(reqwest::Client::new().post(format!("{OAUTH}/token")).form(&[
            ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"), ("client_id", CLIENT_ID), ("device_code", device_code.as_str())])).await?;
        if status == 200 { return minecraft(&v, &app, &state, attempt).await; }
        match v["error"].as_str() {
            Some("authorization_pending") => {}
            Some("slow_down") => wait += 5,
            Some("authorization_declined") => return Err("Rechazaste el inicio de sesión".into()),
            Some("expired_token") => break,
            other => return Err(format!("Error de inicio de sesión: {}", v["error_description"].as_str().or(other).unwrap_or("desconocido"))),
        }
    }
    Err("El código ha caducado".into())
}

/// Entra con un perfil No Premium. No toca las credenciales de Microsoft.
#[tauri::command]
pub async fn login_offline(app: tauri::AppHandle, name: String, state: tauri::State<'_, State>) -> Result<String, String> {
    let name = name.trim();
    if !valid_name(name) { return Err("El nombre debe tener de 3 a 16 caracteres: letras sin acentos, números o _".into()); }
    let attempt = state.2.fetch_add(1, Ordering::SeqCst) + 1; // cancela un inicio con Microsoft a medias
    check_name(name).await?;
    if state.2.load(Ordering::SeqCst) != attempt { return Err("Inicio de sesión cancelado".into()); }
    let file = offline_file(&app)?;
    if let Some(dir) = file.parent() { fs::create_dir_all(dir).map_err(|e| e.to_string())?; }
    fs::write(file, name).map_err(|e| format!("No se pudo guardar el perfil: {e}"))?;
    state.replace(Some(offline_session(name)));
    Ok(name.into())
}

/// Al abrir: recupera la última cuenta usada, si la hay.
#[tauri::command]
pub async fn restore(app: tauri::AppHandle, state: tauri::State<'_, State>) -> Result<Option<User>, String> {
    let attempt = state.2.load(Ordering::SeqCst);
    if let Some(name) = fs::read_to_string(offline_file(&app)?).ok().filter(|n| valid_name(n)) {
        // El nombre pudo registrarse después de guardarse el perfil.
        if let Err(e) = check_name(&name).await {
            if e.contains("cuenta Premium") { let _ = fs::remove_file(offline_file(&app)?); }
            return Err(e);
        }
        state.replace(Some(offline_session(&name)));
        return Ok(Some(User { name, offline: true }));
    }
    let Ok(bytes) = vault()?.get_secret() else { return Ok(None) };
    let refresh = String::from_utf8(bytes).map_err(|e| e.to_string())?;
    let (status, ms) = read(reqwest::Client::new().post(format!("{OAUTH}/token")).form(&[
        ("grant_type", "refresh_token"), ("client_id", CLIENT_ID), ("refresh_token", refresh.as_str()),
        ("scope", "XboxLive.signin offline_access")])).await?;
    if ms["error"] == "invalid_grant" { let _ = vault()?.delete_credential(); return Ok(None); }
    if status != 200 { return Err(format!("No se pudo renovar la sesión (error {status})")); }
    minecraft(&ms, &app, &state, attempt).await.map(|name| Some(User { name, offline: false }))
}

/// Borra la cuenta de Microsoft recordada en este equipo.
pub fn forget_microsoft() { if let Ok(v) = vault() { let _ = v.delete_credential(); } }

#[tauri::command]
pub fn logout(app: tauri::AppHandle, state: tauri::State<'_, State>) {
    let offline = state.is_offline();
    state.2.fetch_add(1, Ordering::SeqCst);
    state.replace(None);
    if let Ok(file) = offline_file(&app) { let _ = fs::remove_file(file); }
    // Salir de un perfil No Premium no borra la cuenta de Microsoft recordada.
    if !offline { forget_microsoft(); }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn uuid_igual_al_de_un_servidor_offline() {
        assert_eq!(offline_uuid("Notch"), "b50ad385829d3141a2167e7d7539ba7f");
        assert_ne!(offline_uuid("notch"), offline_uuid("Notch"));
    }
    #[test]
    fn nombres() {
        for ok in ["abc", "Steve_99", "a234567890123456"] { assert!(valid_name(ok), "{ok}"); }
        for bad in ["", "ab", "a2345678901234567", "con espacio", "ñandú", "--demo", "a;b"] { assert!(!valid_name(bad), "{bad}"); }
    }
    #[test]
    fn nombres_registrados() {
        assert!(name_is_free(404).is_ok() && name_is_free(204).is_ok());
        for status in [200, 403, 429, 500] { assert!(name_is_free(status).is_err(), "{status}"); }
    }
    #[test]
    fn sin_token_no_hay_funciones_premium() {
        let state = State::default();
        *state.1.lock().unwrap() = Some(("token-de-otra-cuenta".into(), true));
        state.replace(Some(offline_session("Steve")));
        assert!(state.is_offline() && state.premium().is_err());
        assert!(state.1.lock().unwrap().is_none());
    }
}
