mod commands;
mod state;

use state::AppState;

pub fn run() {
    let app_state = AppState::init();
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(app_state)
        .invoke_handler(tauri::generate_handler![
            commands::list_projects,
            commands::create_sample_project,
            commands::import_media_project,
            commands::open_project,
            commands::delete_project,
            commands::reveal_in_explorer,
            commands::get_editor_state,
            commands::update_style,
            commands::toggle_word_cut,
            commands::add_or_update_zoom,
            commands::adjust_zoom_scale,
            commands::delete_zoom,
            commands::recluster_zooms,
            commands::update_redactions,
            commands::save_script,
            commands::undo_timeline,
            commands::redo_timeline,
            commands::attach_track,
            commands::render_preview_frame,
            commands::run_silence_cut,
            commands::run_filler_cut,
            commands::run_script_rough_cut,
            commands::run_idle_gap_cut,
            commands::run_llm_rough_cut,
            commands::run_audit,
            commands::get_subtitles,
            commands::get_chapters,
            commands::export_project,
            commands::get_settings,
            commands::update_settings,
            commands::save_llm_api_key,
            commands::has_llm_api_key,
            commands::delete_llm_api_key,
            commands::check_environment,
            commands::set_exclude_from_capture,
        ])
        .run(tauri::generate_context!())
        .expect("error while running FocusCut desktop application");
}
