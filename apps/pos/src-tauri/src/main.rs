//! POS desktop shell. All business logic lives in the central Rust server;
//! this process only hosts the web UI (spec 2: clients never touch the DB).
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    tauri::Builder::default()
        .run(tauri::generate_context!())
        .expect("error while running Restaurant OS POS");
}
