use crate::{auth, download, instances, modpack};
use serde::{Deserialize, Serialize};
use std::{fs, io::{BufRead, BufReader, Read}, process::{Command, Stdio}, thread};
use tauri::{Emitter, Manager};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings { ram_mb: u32, java_path: String, jvm_args: String, width: u32, height: u32, fullscreen: bool }
/// IP del servidor, p. ej. "play.tuservidor.com". Vacía: se abre el menú principal.
const SERVER: &str = "";
#[derive(Serialize, Clone)]
struct Log { time: String, level: &'static str, text: String }
#[derive(Serialize, Clone)]
struct Phase { phase: &'static str, progress: usize }

fn pipe(app: tauri::AppHandle, stream: impl Read + Send + 'static, fallback: &'static str) {
    thread::spawn(move || for text in BufReader::new(stream).lines().map_while(Result::ok) {
        let level = if text.contains("ERROR") { "ERROR" } else if text.contains("WARN") { "WARN" } else { fallback };
        let _ = app.emit("log", Log { time: String::new(), level, text });
    });
}

#[tauri::command]
pub async fn launch(app: tauri::AppHandle, id: String, settings: Settings, session: tauri::State<'_, auth::State>) -> Result<(), String> {
    let root = instances::dir(&app, &id)?;
    let remote = if id == "infinity" { None } else { Some(crate::online::call(&session, reqwest::Method::GET, &format!("instances/{id}"), None, None).await?) };
    let (name, uuid, token) = {
        let guard = session.0.lock().unwrap();
        let s = guard.as_ref().ok_or("Inicia sesión")?;
        (s.name.clone(), s.uuid.clone(), s.token.clone())
    };
    // No Premium: el juego exige el argumento, pero no hay token que enviar.
    let offline = token.is_none();
    let (token, user_type) = match token { Some(t) => (t, "msa"), None => ("0".into(), "legacy") };

    let client = reqwest::Client::new();
    crate::content::step(&app, "Preparando la versión");
    let mut pack = modpack::prepare(&client, &root, remote.as_ref()).await?;
    crate::content::step(&app, "Descargando archivos del juego");
    download::all(&client, std::mem::take(&mut pack.files), |progress| { let _ = app.emit("phase", Phase { phase: "downloading", progress }); }).await?;

    // La versión de Java la indica Mojang para cada versión del juego.
    let java = if settings.java_path.is_empty() {
        let data = app.path().app_data_dir().map_err(|e| e.to_string())?;
        let _ = app.emit("log", Log { time: String::new(), level: "INFO", text: format!("Preparando Java {}", pack.java) });
        crate::java::ensure(&app, &client, &data, pack.java).await?
    } else { settings.java_path.clone().into() };
    if !java.is_file() { return Err("Ruta de Java no válida".into()); }

    if let Some(p) = remote.as_ref().filter(|p| p["loader"] == "Forge") {
        crate::content::step(&app, "Instalando Forge (puede tardar)");
        crate::forge::apply(&client, &root, &mut pack, &java, p["loaderVersion"].as_str().unwrap_or("")).await?;
    }
    if let Some(p) = &remote { crate::content::sync_files(&client, &root, p).await?; crate::protect::sync(&app, &client, &root, p).await?; }

    let classpath = std::env::join_paths(&pack.classpath).map_err(|e| e.to_string())?;
    let natives = root.join("natives");
    fs::create_dir_all(&natives).map_err(|e| e.to_string())?;
    // Argumentos como lista, sin shell: no hay inyección de comandos.
    let mut cmd = Command::new(java);
    cmd.current_dir(&root)
        .arg(format!("-Xmx{}M", settings.ram_mb.clamp(2048, 32768)))
        .args(settings.jvm_args.split_whitespace())
        .arg(format!("-Djava.library.path={}", natives.display()))
        .args(&pack.jvm_args).arg("-cp").arg(classpath).arg(&pack.main_class)
        .args(["--username", &name, "--uuid", &uuid, "--accessToken", &token, "--userType", user_type])
        .args(["--version", &pack.version, "--versionType", "release", "--assetIndex", &pack.asset_index])
        .arg("--gameDir").arg(&root).arg("--assetsDir").arg(root.join("assets"))
        .args(["--width", &settings.width.to_string(), "--height", &settings.height.to_string()])
        .stdout(Stdio::piped()).stderr(Stdio::piped());
    cmd.args(&pack.game_args);
    if let Some(ip) = remote.as_ref().filter(|p| p["autoJoin"] == true).and_then(|p| p["ip"].as_str()).filter(|i| !i.is_empty()) { cmd.args(["--quickPlayMultiplayer", ip]); }
    crate::content::step(&app, "Abriendo Minecraft");
    if !SERVER.is_empty() { cmd.args(["--quickPlayMultiplayer", SERVER]); }
    if settings.fullscreen { cmd.arg("--fullscreen"); }
    let locked = remote.is_some();
    if let Some(p) = &remote { if let Err(e) = crate::protect::unlock(&root, p) { crate::protect::wipe(&root); return Err(e); } }
    let mut child = cmd.spawn().map_err(|e| { if locked { crate::protect::wipe(&root); } e.to_string() })?;
    pipe(app.clone(), child.stdout.take().unwrap(), "INFO");
    pipe(app.clone(), child.stderr.take().unwrap(), "ERROR");
    let _ = app.emit("phase", Phase { phase: "running", progress: 100 });
    let (reporter, played, started) = (app.clone(), id.clone(), std::time::Instant::now());
    thread::spawn(move || { let _ = child.wait(); let minutes = (started.elapsed().as_secs() / 60).min(1440);
        // El tiempo de juego lo registra el servidor, que solo admite cuentas Premium.
        if minutes > 0 && !offline {
            // Dos intentos: tras una partida larga la sesión del servidor habrá caducado.
            for _ in 0..2 {
                let body = serde_json::json!({ "id": played, "minutes": minutes });
                if tauri::async_runtime::block_on(crate::online::call(&reporter.state::<auth::State>(), reqwest::Method::POST, "playtime", Some(body), None)).is_ok() { break; }
            }
        }
        if locked { crate::protect::wipe(&root); } let _ = app.emit("phase", Phase { phase: "ready", progress: 0 }); });
    Ok(())
}
