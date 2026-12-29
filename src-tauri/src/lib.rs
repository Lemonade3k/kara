use std::sync::Mutex;

use kara_audio_io::{list_devices, AudioHost, DeviceList, EngineStatus, StreamConfig};
use kara_dsp::params::{builtin_presets, EngineParams, VocalPreset};
use tauri::State;

struct AppState {
    host: Mutex<AudioHost>,
    params: Mutex<EngineParams>,
}

#[tauri::command]
fn list_audio_devices() -> Result<DeviceList, String> {
    list_devices()
}

#[tauri::command]
fn get_presets() -> Vec<VocalPreset> {
    builtin_presets()
}

#[tauri::command]
fn get_default_params() -> EngineParams {
    EngineParams::default()
}

#[tauri::command]
fn start_engine(config: StreamConfig, state: State<'_, AppState>) -> Result<(), String> {
    let params = state
        .params
        .lock()
        .map_err(|_| "State lock error".to_string())?
        .clone();
    let mut host = state
        .host
        .lock()
        .map_err(|_| "Audio host lock error".to_string())?;
    host.set_params(params);
    host.start(config)
}

#[tauri::command]
fn stop_engine(state: State<'_, AppState>) -> Result<(), String> {
    let mut host = state
        .host
        .lock()
        .map_err(|_| "Audio host lock error".to_string())?;
    host.stop();
    Ok(())
}

#[tauri::command]
fn update_params(mut params: EngineParams, state: State<'_, AppState>) -> Result<(), String> {
    params.sanitize();
    if let Ok(mut saved) = state.params.lock() {
        *saved = params.clone();
    }
    let mut host = state
        .host
        .lock()
        .map_err(|_| "Audio host lock error".to_string())?;
    host.set_params(params);
    Ok(())
}

#[tauri::command]
fn clear_notches(state: State<'_, AppState>) -> Result<(), String> {
    let host = state
        .host
        .lock()
        .map_err(|_| "Audio host lock error".to_string())?;
    host.clear_notches();
    Ok(())
}

#[tauri::command]
fn learn_noise_profile(state: State<'_, AppState>) -> Result<(), String> {
    let mut host = state
        .host
        .lock()
        .map_err(|_| "Audio host lock error".to_string())?;
    host.learn_noise_profile();
    Ok(())
}

#[tauri::command]
fn clear_noise_profile(state: State<'_, AppState>) -> Result<(), String> {
    let mut host = state
        .host
        .lock()
        .map_err(|_| "Audio host lock error".to_string())?;
    host.clear_noise_profile();
    Ok(())
}

#[tauri::command]
fn start_latency_probe(state: State<'_, AppState>) -> Result<(), String> {
    let host = state
        .host
        .lock()
        .map_err(|_| "Audio host lock error".to_string())?;
    host.start_latency_probe();
    Ok(())
}

#[tauri::command]
fn set_key_detect(
    enabled: bool,
    output_device_id: Option<String>,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let mut host = state
        .host
        .lock()
        .map_err(|_| "Audio host lock error".to_string())?;
    host.set_key_detect(enabled, output_device_id)
}

#[tauri::command]
fn get_status(state: State<'_, AppState>) -> Result<EngineStatus, String> {
    let host = state
        .host
        .lock()
        .map_err(|_| "Audio host lock error".to_string())?;
    Ok(host.status())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let default_params = EngineParams::default();
    let state = AppState {
        host: Mutex::new(AudioHost::new(default_params.clone())),
        params: Mutex::new(default_params),
    };

    tauri::Builder::default()
        .manage(state)
        .invoke_handler(tauri::generate_handler![
            list_audio_devices,
            get_presets,
            get_default_params,
            start_engine,
            stop_engine,
            update_params,
            clear_notches,
            learn_noise_profile,
            clear_noise_profile,
            start_latency_probe,
            set_key_detect,
            get_status,
        ])
        .run(tauri::generate_context!())
        .expect("error while running KaraStudio");
}
