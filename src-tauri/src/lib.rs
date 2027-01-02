pub mod cache;
mod commands;
mod db;
pub mod embedding;
pub mod error;
mod model_pack;
pub mod models;
mod ocr;
mod protocol;
mod state;
mod tray;
mod update;
mod window_state;

use tauri::{Manager, RunEvent, WindowEvent};

pub fn run() {
    tauri::Builder::default()
        // 单实例插件需最先注册：重复启动时仅唤起已运行的主窗口，不再创建新窗口。
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            tray::show_main_window(app);
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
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
            app.manage(embedding::local::LocalModels::new(&data_dir));
            app.manage(ocr::Models::new(&data_dir));
            app.manage(window_state::WindowStateTracker::default());
            tray::setup_tray(app)?;
            window_state::init(app.handle());
            Ok(())
        })
        .on_window_event(|window, event| match event {
            WindowEvent::CloseRequested { api, .. } if window.label() == "main" => {
                window_state::persist(window.app_handle());
                tray::handle_close_requested(window, api);
            }
            WindowEvent::Moved(_) | WindowEvent::Resized(_) if window.label() == "main" => {
                window_state::track(window.app_handle());
            }
            _ => {}
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_app_info,
            commands::list_roots,
            commands::add_root,
            commands::remove_root,
            commands::open_root,
            commands::get_images,
            commands::search_images,
            ocr::ocr_model_status,
            ocr::download_ocr_model,
            ocr::cancel_ocr_download,
            ocr::remove_ocr_model,
            ocr::ocr_stats,
            ocr::ocr_document,
            embedding::list_embedding_catalog,
            embedding::save_embedding_profile,
            embedding::delete_embedding_profile,
            embedding::set_embedding_api_key,
            embedding::clear_embedding_api_key,
            embedding::test_embedding_profile,
            embedding::get_embedding_verification,
            embedding::import_embedding_verification,
            embedding::list_embedding_failures,
            embedding::export_embedding_failures,
            embedding::set_embedding_grant,
            embedding::embedding_stats,
            embedding::search_semantic,
            embedding::rerank_semantic,
            embedding::clear_semantic_search,
            embedding::save_rerank_profile,
            embedding::delete_rerank_profile,
            embedding::set_rerank_api_key,
            embedding::clear_rerank_api_key,
            embedding::test_rerank_profile,
            embedding::save_embedding_template,
            embedding::delete_embedding_template,
            embedding::download_embedding_model,
            embedding::cancel_embedding_model_download,
            embedding::remove_embedding_model,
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
            commands::merge_tags,
            commands::delete_tag,
            commands::get_image_tag_names,
            commands::set_image_tag_names,
            commands::list_tag_images,
            commands::get_settings,
            commands::set_setting,
            commands::set_settings,
            commands::start_cache_job,
            commands::cancel_cache_job,
            commands::pause_cache_job,
            commands::resume_cache_job,
            commands::get_job_status,
            commands::check_for_update,
            commands::open_release_url,
            commands::open_web_url,
            tray::resolve_close_request,
            tray::set_tray_language,
        ])
        .build(tauri::generate_context!())
        .expect("error while building Imagin")
        .run(|app_handle, event| {
            if let RunEvent::Exit = event {
                window_state::persist(app_handle);
            }
        });
}
