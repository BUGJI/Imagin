pub mod cache;
mod commands;
mod db;
pub mod models;
mod protocol;
mod state;
mod tray;
mod update;

use tauri::{Manager, WindowEvent};

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .register_asynchronous_uri_scheme_protocol("imagin", protocol::handle)
        .setup(|app| {
            let data_dir = app
                .path()
                .app_data_dir()
                .map_err(|e| std::io::Error::other(e.to_string()))?;
            std::fs::create_dir_all(&data_dir)?;
            let app_db = db::AppDb::open(&data_dir.join("imagin.db"))
                .map_err(|e| std::io::Error::other(e.to_string()))?;
            let app_state =
                state::AppState::new(app_db).map_err(|e| std::io::Error::other(e.to_string()))?;
            app.manage(app_state);
            tray::setup_tray(app)?;
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                tray::handle_close_requested(window, api);
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_app_info,
            commands::list_roots,
            commands::add_root,
            commands::remove_root,
            commands::open_root,
            commands::get_images,
            commands::search_images,
            commands::list_folders,
            commands::reveal_image,
            commands::copy_image_file,
            commands::copy_image_content,
            commands::list_favorite_rels,
            commands::list_favorites,
            commands::set_favorite,
            commands::clear_favorites,
            commands::list_tags,
            commands::create_tag,
            commands::rename_tag,
            commands::delete_tag,
            commands::get_image_tag_names,
            commands::set_image_tag_names,
            commands::list_tag_images,
            commands::get_settings,
            commands::set_setting,
            commands::set_settings,
            commands::start_cache_job,
            commands::cancel_cache_job,
            commands::get_job_status,
            commands::check_for_update,
            commands::open_release_url,
            tray::resolve_close_request,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Imagin");
}
