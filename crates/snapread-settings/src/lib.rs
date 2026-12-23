pub mod form;
mod ui;

pub use form::{
    annotate_backend_options, backup_path, capture_backend_options, copy_mode_options,
    load_form_from_path, ocr_engine_options, panel_backend_options, parse_annotate_backend,
    parse_capture_backend, parse_copy_mode, parse_ocr_engine, parse_optional_proxy_mode,
    parse_panel_backend, parse_proxy_mode, parse_translate_engine, proxy_mode_options,
    save_form_to_path, serialize_config, target_lang_options, translate_engine_options,
    translate_llm_proxy_mode_options, DropdownOption, SettingsForm,
};
pub use ui::run_settings;
