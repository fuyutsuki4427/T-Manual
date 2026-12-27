mod clipboard;
mod commands;
mod continuous_capture;
mod db;
mod error;
mod files;
mod html_preview;
mod models;
mod preassembly;
mod rtf;
mod toc_import;
mod word_export;

fn startup_error(message: &str) {
    eprintln!("{message}");
    #[cfg(windows)]
    {
        use windows::core::{w, HSTRING};
        use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK};
        // No WebView exists yet when opening the portable database fails.
        unsafe {
            let _ = MessageBoxW(None, &HSTRING::from(message), w!("T-Manual"), MB_ICONERROR | MB_OK);
        }
    }
}

pub fn run() {
    let state = match commands::AppState::open() {
        Ok(state) => state,
        Err(error) => {
            startup_error(&format!(
                "主模板库打开失败。请保留完整 data 目录，检查目录写入权限、磁盘空间和文件占用情况。\n\n{error}"
            ));
            return;
        }
    };
    let result = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(state)
        .invoke_handler(tauri::generate_handler![
            commands::get_app_info,
            commands::compact_database,
            commands::list_nodes,
            commands::list_platforms,
            commands::create_platform,
            commands::update_platform,
            commands::reorder_platforms,
            commands::delete_platform,
            commands::list_languages,
            commands::upsert_language,
            commands::delete_language,
            commands::copy_fragment_to_lang,
            commands::create_node,
            commands::read_clipboard_text,
            commands::parse_toc_outline,
            commands::batch_create_nodes,
            commands::update_node,
            commands::rename_node_tag,
            commands::delete_node_tag,
            commands::move_node,
            commands::duplicate_node,
            commands::delete_node,
            commands::get_fragment,
            commands::list_fragment_images,
            commands::list_parallel_images,
            commands::capture_parallel_images_from_clipboard,
            commands::add_parallel_images_from_files,
            commands::add_parallel_image_base64,
            commands::update_parallel_image_note,
            commands::delete_parallel_image,
            commands::copy_parallel_image_to_clipboard,
            commands::capture_fragment_from_clipboard,
            commands::delete_fragment,
            commands::preview_rendered_fragment,
            commands::preview_manual_assembly,
            commands::copy_rendered_fragment_to_clipboard,
            commands::export_rendered_fragment_to_word,
            commands::quick_open_fragment_in_word,
            commands::export_assembled_manual_to_word,
            commands::copy_raw_fragment_to_clipboard,
            commands::list_variables,
            commands::upsert_variable,
            commands::update_variable_description,
            commands::delete_variable,
            commands::create_binding,
            commands::update_binding,
            commands::set_fragment_global_decoupled,
            commands::set_fragment_binding_excluded,
            commands::delete_binding,
            commands::rebind_stale_binding,
            commands::locate_variable_matches,
            commands::list_presets,
            commands::create_preset,
            commands::update_preset,
            commands::set_preset_values,
            commands::patch_preset_values,
            commands::delete_preset,
            commands::export_backup_zip,
            commands::import_backup_zip,
            commands::continuous_capture::get_continuous_capture_state,
            commands::continuous_capture::start_continuous_capture,
            commands::continuous_capture::pause_continuous_capture,
            commands::continuous_capture::resume_continuous_capture,
            commands::continuous_capture::stop_continuous_capture,
            commands::continuous_capture::set_continuous_capture_options,
            commands::continuous_capture::toggle_capture_floating_window,
            commands::continuous_capture::undo_last_capture_item,
            commands::continuous_capture::delete_capture_items,
            commands::continuous_capture::clear_capture_session,
            commands::continuous_capture::update_capture_item,
            commands::continuous_capture::batch_update_capture_items,
            commands::continuous_capture::reorder_capture_items,
            commands::continuous_capture::auto_infer_capture_hierarchy,
            commands::continuous_capture::get_capture_item_preview,
            commands::continuous_capture::commit_capture_session,
            commands::preassembly::save_pm_preassembly_draft,
            commands::preassembly::load_pm_preassembly_draft,
            commands::preassembly::clear_pm_preassembly_draft,
            commands::preassembly::export_preassembly_from_master,
            commands::preassembly::inspect_preassembly_package,
            commands::preassembly::import_preassembly_package,
            commands::preassembly::list_preassembly_workspaces,
            commands::preassembly::get_preassembly_workspace_state,
            commands::preassembly::update_preassembly_meta,
            commands::preassembly::set_preassembly_overrides,
            commands::preassembly::upsert_preassembly_note,
            commands::preassembly::delete_preassembly_note,
            commands::preassembly::create_node_from_gap_note,
            commands::preassembly::set_preassembly_node_task,
            commands::preassembly::export_preassembly_workspace,
            commands::preassembly::delete_preassembly_workspace,
        ])
        .run(tauri::generate_context!());
    if let Err(error) = result {
        startup_error(&format!("桌面程序启动或运行失败。\n\n{error}"));
    }
}
