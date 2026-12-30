#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod auth; mod download; mod modpack; mod instances; mod java; mod launch; mod online; mod protect; mod forge; mod content;
fn main() {
    let mut builder = tauri::Builder::default();
    if option_env!("IL_UPDATE").is_some() { builder = builder.plugin(tauri_plugin_updater::Builder::new().build()); }
    builder
        .manage(auth::State::default())
        .setup(|app| { use tauri::Manager; protect::clean_all(&app.path().app_data_dir()?); Ok(()) })
        .invoke_handler(tauri::generate_handler![instances::list_instances, java::detect_java, launch::launch, auth::login_start, auth::login_wait, auth::login_offline, auth::restore, auth::logout, online::skin_upload, online::skin_reset, online::is_admin, online::server_call, online::server_url, online::open_link, online::skin_url, content::import_zip, content::repair, content::update, content::uninstall])
        .run(tauri::generate_context!())
        .expect("error al iniciar Infinity Launcher");
}
