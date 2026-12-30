use serde::{Deserialize, Serialize};
use std::{fs, path::PathBuf};
use tauri::Manager;

#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Instance { pub id: String, pub name: String, pub version: String, pub loader: String, pub mods: u32, pub last_played: String }

/// Los ids forman parte de rutas: se rechaza todo lo que permita salir de la carpeta.
pub fn dir(app: &tauri::AppHandle, id: &str) -> Result<PathBuf, String> {
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') { return Err("Id no válido".into()); }
    Ok(app.path().app_data_dir().map_err(|e| e.to_string())?.join("instances").join(id))
}

#[tauri::command]
pub fn list_instances(app: tauri::AppHandle) -> Result<Vec<Instance>, String> {
    let root = app.path().app_data_dir().map_err(|e| e.to_string())?.join("instances");
    let mut list = vec![Instance { id: "infinity".into(), name: "Infinity Games".into(), version: "1.21.1".into(), loader: "Fabric".into(), mods: 20, last_played: "Nunca".into() }];
    let Ok(entries) = fs::read_dir(root) else { return Ok(list) };
    list.extend(entries.flatten().filter_map(|e| fs::read(e.path().join("instance.json")).ok())
        .filter_map(|b| serde_json::from_slice::<Instance>(&b).ok()));
    Ok(list)
}
