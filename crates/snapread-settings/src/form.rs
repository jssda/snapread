use snapread_core::config::{
    self, AnnotateBackendKind, AnnotateConfig, AnnotateStep, CaptureBackendKind, CaptureConfig,
    Config, CopyMode, GeneralConfig, GoogleConfig, LlmConfig, LlmOverride, NotifyConfig, OcrConfig,
    OcrEngineKind, PanelBackend, PanelConfig, ProxyMode, TranslateConfig, TranslateEngineKind,
    TARGET_LANG_OPTIONS,
};
use snapread_core::{Result, SnapreadError};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DropdownOption {
    pub value: String,
    pub label: String,
}

fn option(value: &str, label: &str) -> DropdownOption {
    DropdownOption {
        value: value.to_string(),
        label: label.to_string(),
    }
}

fn value_options(values: &[&str]) -> Vec<DropdownOption> {
    values.iter().map(|value| option(value, value)).collect()
}

pub fn ocr_engine_options() -> Vec<DropdownOption> {
    value_options(&["auto", "rapidocr_py", "llm"])
}

pub fn translate_engine_options() -> Vec<DropdownOption> {
    value_options(&["inherit", "google", "llm"])
}

pub fn target_lang_options() -> Vec<DropdownOption> {
    TARGET_LANG_OPTIONS
        .iter()
        .map(|(code, label)| DropdownOption {
            value: (*code).to_string(),
            label: format!("{label} ({code})"),
        })
        .collect()
}

pub fn proxy_mode_options() -> Vec<DropdownOption> {
    value_options(&["system", "direct", "custom"])
}

pub fn translate_llm_proxy_mode_options() -> Vec<DropdownOption> {
    let mut options = vec![option("", "inherit (OCR LLM)")];
    options.extend(proxy_mode_options());
    options
}

pub fn capture_backend_options() -> Vec<DropdownOption> {
    value_options(&[
        "auto", "dms", "grim", "portal", "gnome", "macos", "win", "x11",
    ])
}

pub fn annotate_backend_options() -> Vec<DropdownOption> {
    value_options(&["auto", "host", "external", "builtin", "none"])
}

pub fn panel_backend_options() -> Vec<DropdownOption> {
    value_options(&["auto", "gtk-layer", "gtk-window", "none"])
}

pub fn copy_mode_options() -> Vec<DropdownOption> {
    value_options(&["text", "translation", "both"])
}

fn config_error(message: impl Into<String>) -> SnapreadError {
    SnapreadError::Config(message.into())
}

pub fn parse_ocr_engine(value: &str) -> Result<OcrEngineKind> {
    match value {
        "auto" => Ok(OcrEngineKind::Auto),
        "rapidocr_py" => Ok(OcrEngineKind::RapidOcrPy),
        "llm" => Ok(OcrEngineKind::Llm),
        other => Err(config_error(format!("不支持的 OCR 引擎: {other}"))),
    }
}

pub fn parse_translate_engine(value: &str) -> Result<TranslateEngineKind> {
    match value {
        "inherit" => Ok(TranslateEngineKind::Inherit),
        "google" => Ok(TranslateEngineKind::Google),
        "llm" => Ok(TranslateEngineKind::Llm),
        other => Err(config_error(format!("不支持的翻译引擎: {other}"))),
    }
}

pub fn parse_proxy_mode(value: &str) -> Result<ProxyMode> {
    match value {
        "system" => Ok(ProxyMode::System),
        "direct" => Ok(ProxyMode::Direct),
        "custom" => Ok(ProxyMode::Custom),
        other => Err(config_error(format!("不支持的代理模式: {other}"))),
    }
}

pub fn parse_optional_proxy_mode(value: &str) -> Result<Option<ProxyMode>> {
    match value {
        "" | "inherit" => Ok(None),
        other => parse_proxy_mode(other).map(Some),
    }
}

pub fn parse_capture_backend(value: &str) -> Result<CaptureBackendKind> {
    match value {
        "auto" => Ok(CaptureBackendKind::Auto),
        "dms" => Ok(CaptureBackendKind::Dms),
        "grim" => Ok(CaptureBackendKind::Grim),
        "portal" => Ok(CaptureBackendKind::Portal),
        "gnome" => Ok(CaptureBackendKind::Gnome),
        "macos" => Ok(CaptureBackendKind::Macos),
        "win" => Ok(CaptureBackendKind::Win),
        "x11" => Ok(CaptureBackendKind::X11),
        other => Err(config_error(format!("不支持的抓图后端: {other}"))),
    }
}

pub fn parse_annotate_backend(value: &str) -> Result<AnnotateBackendKind> {
    match value {
        "auto" => Ok(AnnotateBackendKind::Auto),
        "host" => Ok(AnnotateBackendKind::Host),
        "external" => Ok(AnnotateBackendKind::External),
        "builtin" => Ok(AnnotateBackendKind::Builtin),
        "none" => Ok(AnnotateBackendKind::None),
        other => Err(config_error(format!("不支持的标注后端: {other}"))),
    }
}

pub fn parse_panel_backend(value: &str) -> Result<PanelBackend> {
    match value {
        "auto" => Ok(PanelBackend::Auto),
        "gtk-layer" | "gtk_layer" => Ok(PanelBackend::GtkLayer),
        "gtk-window" | "gtk_window" => Ok(PanelBackend::GtkWindow),
        "none" => Ok(PanelBackend::None),
        other => Err(config_error(format!("不支持的面板后端: {other}"))),
    }
}

pub fn parse_copy_mode(value: &str) -> Result<CopyMode> {
    match value {
        "text" => Ok(CopyMode::Text),
        "translation" => Ok(CopyMode::Translation),
        "both" => Ok(CopyMode::Both),
        other => Err(config_error(format!("不支持的自动复制模式: {other}"))),
    }
}

fn parse_u64_field(value: &str, field: &str) -> Result<u64> {
    value
        .trim()
        .parse::<u64>()
        .map_err(|_| config_error(format!("{field} 必须是数字: {value}")))
}

fn optional_field(value: &str) -> Option<String> {
    if value.trim().is_empty() {
        None
    } else {
        Some(value.to_string())
    }
}

fn panel_backend_to_form(backend: PanelBackend) -> &'static str {
    match backend {
        PanelBackend::Auto => "auto",
        PanelBackend::GtkLayer => "gtk-layer",
        PanelBackend::GtkWindow => "gtk-window",
        PanelBackend::None => "none",
    }
}

fn copy_mode_to_form(mode: CopyMode) -> &'static str {
    match mode {
        CopyMode::Text => "text",
        CopyMode::Translation => "translation",
        CopyMode::Both => "both",
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct SettingsForm {
    pub ocr_engine: String,
    pub rapidocr_python: String,
    pub rapidocr_helper: String,
    pub ocr_lang: String,
    pub ocr_timeout_ms: String,
    pub ocr_llm_base_url: String,
    pub ocr_llm_endpoint: String,
    pub ocr_llm_model: String,
    pub ocr_llm_api_key_env: String,
    pub ocr_llm_proxy_mode: String,
    pub ocr_llm_proxy: String,
    pub translate_engine: String,
    pub target_lang: String,
    pub google_proxy_mode: String,
    pub google_proxy: String,
    pub translate_llm_base_url: String,
    pub translate_llm_endpoint: String,
    pub translate_llm_model: String,
    pub translate_llm_api_key_env: String,
    pub translate_llm_proxy_mode: String,
    pub translate_llm_proxy: String,
    pub capture_backend: String,
    pub annotate_backend: String,
    pub panel_backend: String,
    pub copy_mode: String,
    pub remember_position: bool,
    pub notify_enabled: bool,
    pub general_lang: String,
    // 以下字段不在设置界面暴露, 保存时原样保留
    pub capture_annotate_mode: bool,
    pub annotate_order: Vec<AnnotateStep>,
    pub annotate_external_command: String,
    pub ocr_order: Vec<OcrEngineKind>,
    pub ocr_llm_timeout_ms: u64,
    pub ocr_llm_max_tokens: u32,
    pub ocr_llm_disable_thinking: bool,
    pub google_timeout_ms: u64,
    pub translate_llm_timeout_ms: Option<u64>,
}

impl Default for SettingsForm {
    fn default() -> Self {
        Self::from_config(&Config::default())
    }
}

impl SettingsForm {
    pub fn from_config(config: &Config) -> Self {
        Self {
            ocr_engine: config.ocr.engine.as_str().to_string(),
            rapidocr_python: config.ocr.rapidocr_python.clone(),
            rapidocr_helper: config.ocr.rapidocr_helper.clone(),
            ocr_lang: config.ocr.lang.clone(),
            ocr_timeout_ms: config.ocr.timeout_ms.to_string(),
            ocr_llm_base_url: config.ocr.llm.base_url.clone(),
            ocr_llm_endpoint: config.ocr.llm.endpoint.clone(),
            ocr_llm_model: config.ocr.llm.model.clone(),
            ocr_llm_api_key_env: config.ocr.llm.api_key_env.clone(),
            ocr_llm_proxy_mode: config.ocr.llm.proxy_mode.as_str().to_string(),
            ocr_llm_proxy: config.ocr.llm.proxy.clone(),
            translate_engine: config.translate.engine.as_str().to_string(),
            target_lang: config.translate.target_lang.clone(),
            google_proxy_mode: config.translate.google.proxy_mode.as_str().to_string(),
            google_proxy: config.translate.google.proxy.clone(),
            translate_llm_base_url: config.translate.llm.base_url.clone().unwrap_or_default(),
            translate_llm_endpoint: config.translate.llm.endpoint.clone().unwrap_or_default(),
            translate_llm_model: config.translate.llm.model.clone().unwrap_or_default(),
            translate_llm_api_key_env: config.translate.llm.api_key_env.clone().unwrap_or_default(),
            translate_llm_proxy_mode: config
                .translate
                .llm
                .proxy_mode
                .map(ProxyMode::as_str)
                .unwrap_or("")
                .to_string(),
            translate_llm_proxy: config.translate.llm.proxy.clone().unwrap_or_default(),
            capture_backend: config.capture.backend.as_str().to_string(),
            annotate_backend: config.annotate.backend.as_str().to_string(),
            panel_backend: panel_backend_to_form(config.panel.backend).to_string(),
            copy_mode: copy_mode_to_form(config.panel.copy_mode).to_string(),
            remember_position: config.panel.remember_position,
            notify_enabled: config.notify.enabled,
            general_lang: config.general.lang.clone(),
            capture_annotate_mode: config.capture.annotate_mode,
            annotate_order: config.annotate.order.clone(),
            annotate_external_command: config.annotate.external_command.clone(),
            ocr_order: config.ocr.order.clone(),
            ocr_llm_timeout_ms: config.ocr.llm.timeout_ms,
            ocr_llm_max_tokens: config.ocr.llm.max_tokens,
            ocr_llm_disable_thinking: config.ocr.llm.disable_thinking,
            google_timeout_ms: config.translate.google.timeout_ms,
            translate_llm_timeout_ms: config.translate.llm.timeout_ms,
        }
    }

    pub fn to_config(&self) -> Result<Config> {
        Ok(Config {
            capture: CaptureConfig {
                backend: parse_capture_backend(&self.capture_backend)?,
                annotate_mode: self.capture_annotate_mode,
            },
            annotate: AnnotateConfig {
                backend: parse_annotate_backend(&self.annotate_backend)?,
                order: self.annotate_order.clone(),
                external_command: self.annotate_external_command.clone(),
            },
            ocr: OcrConfig {
                engine: parse_ocr_engine(&self.ocr_engine)?,
                order: self.ocr_order.clone(),
                rapidocr_python: self.rapidocr_python.clone(),
                rapidocr_helper: self.rapidocr_helper.clone(),
                lang: self.ocr_lang.clone(),
                timeout_ms: parse_u64_field(&self.ocr_timeout_ms, "ocr.timeout_ms")?,
                llm: LlmConfig {
                    base_url: self.ocr_llm_base_url.clone(),
                    endpoint: self.ocr_llm_endpoint.clone(),
                    model: self.ocr_llm_model.clone(),
                    api_key_env: self.ocr_llm_api_key_env.clone(),
                    proxy_mode: parse_proxy_mode(&self.ocr_llm_proxy_mode)?,
                    proxy: self.ocr_llm_proxy.clone(),
                    timeout_ms: self.ocr_llm_timeout_ms,
                    max_tokens: self.ocr_llm_max_tokens,
                    disable_thinking: self.ocr_llm_disable_thinking,
                },
            },
            translate: TranslateConfig {
                engine: parse_translate_engine(&self.translate_engine)?,
                target_lang: self.target_lang.clone(),
                google: GoogleConfig {
                    proxy_mode: parse_proxy_mode(&self.google_proxy_mode)?,
                    proxy: self.google_proxy.clone(),
                    timeout_ms: self.google_timeout_ms,
                },
                llm: LlmOverride {
                    base_url: optional_field(&self.translate_llm_base_url),
                    endpoint: optional_field(&self.translate_llm_endpoint),
                    model: optional_field(&self.translate_llm_model),
                    api_key_env: optional_field(&self.translate_llm_api_key_env),
                    proxy_mode: parse_optional_proxy_mode(&self.translate_llm_proxy_mode)?,
                    proxy: optional_field(&self.translate_llm_proxy),
                    timeout_ms: self.translate_llm_timeout_ms,
                    max_tokens: None,
                    disable_thinking: None,
                },
            },
            panel: PanelConfig {
                backend: parse_panel_backend(&self.panel_backend)?,
                remember_position: self.remember_position,
                copy_mode: parse_copy_mode(&self.copy_mode)?,
            },
            notify: NotifyConfig {
                enabled: self.notify_enabled,
            },
            general: GeneralConfig {
                lang: self.general_lang.clone(),
            },
        })
    }
}

pub fn load_form_from_path(path: &Path) -> Result<SettingsForm> {
    let config = config::load_from_path(path)?;
    Ok(SettingsForm::from_config(&config))
}

pub fn backup_path(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(".bak");
    PathBuf::from(name)
}

fn temp_path(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(format!(".tmp-{}", std::process::id()));
    PathBuf::from(name)
}

pub fn serialize_config(config: &Config) -> Result<String> {
    toml::to_string_pretty(config).map_err(|err| config_error(format!("序列化配置失败: {err}")))
}

pub fn save_form_to_path(path: &Path, form: &SettingsForm) -> Result<()> {
    let config = form.to_config()?;
    config.validate()?;
    let content = serialize_config(&config)?;
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|err| {
                SnapreadError::io(format!("创建配置目录失败: {}", parent.display()), err)
            })?;
        }
    }
    if path.is_file() {
        let backup = backup_path(path);
        std::fs::copy(path, &backup)
            .map_err(|err| SnapreadError::io(format!("备份配置失败: {}", backup.display()), err))?;
    }
    let temp = temp_path(path);
    std::fs::write(&temp, content)
        .map_err(|err| SnapreadError::io(format!("写入配置失败: {}", temp.display()), err))?;
    if let Err(err) = std::fs::rename(&temp, path) {
        let _ = std::fs::remove_file(&temp);
        return Err(SnapreadError::io(
            format!("写入配置失败: {}", path.display()),
            err,
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use snapread_core::config::TARGET_LANGS;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/test-tmp")
            .join(format!("settings-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn sample_config() -> Config {
        let mut config = Config::default();
        config.capture.backend = CaptureBackendKind::Grim;
        config.capture.annotate_mode = true;
        config.annotate.backend = AnnotateBackendKind::External;
        config.annotate.order = vec![AnnotateStep::External, AnnotateStep::Host];
        config.annotate.external_command = "my-annotate {in} {out}".into();
        config.ocr.engine = OcrEngineKind::Llm;
        config.ocr.order = vec![OcrEngineKind::Llm, OcrEngineKind::RapidOcrPy];
        config.ocr.rapidocr_python = "/opt/py".into();
        config.ocr.rapidocr_helper = "/opt/helper.py".into();
        config.ocr.lang = "en".into();
        config.ocr.timeout_ms = 5000;
        config.ocr.llm.base_url = "http://127.0.0.1:9000/v1".into();
        config.ocr.llm.endpoint = "/v1/chat".into();
        config.ocr.llm.model = "vision".into();
        config.ocr.llm.api_key_env = "MY_KEY".into();
        config.ocr.llm.proxy_mode = ProxyMode::Custom;
        config.ocr.llm.proxy = "http://127.0.0.1:7890".into();
        config.ocr.llm.timeout_ms = 12345;
        config.translate.engine = TranslateEngineKind::Llm;
        config.translate.target_lang = "ja".into();
        config.translate.google.proxy_mode = ProxyMode::Direct;
        config.translate.google.proxy = "http://127.0.0.1:8080".into();
        config.translate.google.timeout_ms = 22222;
        config.translate.llm.base_url = Some("http://text".into());
        config.translate.llm.endpoint = Some("/text".into());
        config.translate.llm.model = Some("text-model".into());
        config.translate.llm.api_key_env = Some("TEXT_KEY".into());
        config.translate.llm.proxy_mode = Some(ProxyMode::Custom);
        config.translate.llm.proxy = Some("http://127.0.0.1:9999".into());
        config.translate.llm.timeout_ms = Some(33333);
        config.panel.backend = PanelBackend::GtkWindow;
        config.panel.remember_position = false;
        config.panel.copy_mode = CopyMode::Text;
        config.notify.enabled = false;
        config.general.lang = "en".into();
        config
    }

    #[test]
    fn form_config_roundtrip_preserves_all_fields() {
        let config = sample_config();
        let form = SettingsForm::from_config(&config);
        let back = form.to_config().unwrap();
        assert_eq!(back, config);
        assert_eq!(SettingsForm::from_config(&back), form);
    }

    #[test]
    fn form_edits_map_to_config_fields() {
        let form = SettingsForm {
            ocr_engine: "llm".into(),
            rapidocr_python: "/tmp/py".into(),
            rapidocr_helper: "/tmp/helper.py".into(),
            ocr_lang: "en".into(),
            ocr_timeout_ms: "12345".into(),
            ocr_llm_base_url: "http://ocr".into(),
            ocr_llm_endpoint: "/ocr".into(),
            ocr_llm_model: "ocr-model".into(),
            ocr_llm_api_key_env: "OCR_KEY".into(),
            ocr_llm_proxy_mode: "custom".into(),
            ocr_llm_proxy: "http://127.0.0.1:7890".into(),
            translate_engine: "google".into(),
            target_lang: "ja".into(),
            google_proxy_mode: "direct".into(),
            google_proxy: "http://127.0.0.1:8080".into(),
            translate_llm_base_url: "http://text".into(),
            translate_llm_endpoint: "/text".into(),
            translate_llm_model: "text-model".into(),
            translate_llm_api_key_env: "TEXT_KEY".into(),
            translate_llm_proxy_mode: "custom".into(),
            translate_llm_proxy: "http://127.0.0.1:9999".into(),
            capture_backend: "grim".into(),
            annotate_backend: "builtin".into(),
            panel_backend: "gtk-window".into(),
            copy_mode: "text".into(),
            remember_position: false,
            notify_enabled: false,
            general_lang: "zh-CN".into(),
            ..SettingsForm::default()
        };

        let config = form.to_config().unwrap();
        config.validate().unwrap();
        assert_eq!(config.ocr.engine, OcrEngineKind::Llm);
        assert_eq!(config.ocr.rapidocr_python, "/tmp/py");
        assert_eq!(config.ocr.rapidocr_helper, "/tmp/helper.py");
        assert_eq!(config.ocr.lang, "en");
        assert_eq!(config.ocr.timeout_ms, 12345);
        assert_eq!(config.ocr.llm.base_url, "http://ocr");
        assert_eq!(config.ocr.llm.endpoint, "/ocr");
        assert_eq!(config.ocr.llm.model, "ocr-model");
        assert_eq!(config.ocr.llm.api_key_env, "OCR_KEY");
        assert_eq!(config.ocr.llm.proxy_mode, ProxyMode::Custom);
        assert_eq!(config.ocr.llm.proxy, "http://127.0.0.1:7890");
        assert_eq!(config.translate.engine, TranslateEngineKind::Google);
        assert_eq!(config.translate.target_lang, "ja");
        assert_eq!(config.translate.google.proxy_mode, ProxyMode::Direct);
        assert_eq!(config.translate.google.proxy, "http://127.0.0.1:8080");
        assert_eq!(
            config.translate.llm.base_url.as_deref(),
            Some("http://text")
        );
        assert_eq!(config.translate.llm.endpoint.as_deref(), Some("/text"));
        assert_eq!(config.translate.llm.model.as_deref(), Some("text-model"));
        assert_eq!(
            config.translate.llm.api_key_env.as_deref(),
            Some("TEXT_KEY")
        );
        assert_eq!(config.translate.llm.proxy_mode, Some(ProxyMode::Custom));
        assert_eq!(
            config.translate.llm.proxy.as_deref(),
            Some("http://127.0.0.1:9999")
        );
        assert_eq!(config.capture.backend, CaptureBackendKind::Grim);
        assert_eq!(config.annotate.backend, AnnotateBackendKind::Builtin);
        assert_eq!(config.panel.backend, PanelBackend::GtkWindow);
        assert_eq!(config.panel.copy_mode, CopyMode::Text);
        assert!(!config.panel.remember_position);
        assert!(!config.notify.enabled);
        assert_eq!(config.general.lang, "zh-CN");
    }

    #[test]
    fn empty_translate_llm_fields_become_inherit() {
        let form = SettingsForm {
            translate_llm_base_url: "   ".into(),
            translate_llm_endpoint: "".into(),
            translate_llm_model: "".into(),
            translate_llm_api_key_env: "".into(),
            translate_llm_proxy_mode: "".into(),
            translate_llm_proxy: "".into(),
            ..SettingsForm::default()
        };
        let config = form.to_config().unwrap();
        assert_eq!(config.translate.llm, LlmOverride::default());
        config.validate().unwrap();
    }

    #[test]
    fn invalid_forms_are_rejected() {
        let form = SettingsForm {
            ocr_engine: "bogus".into(),
            ..SettingsForm::default()
        };
        assert!(form.to_config().is_err());

        let form = SettingsForm {
            ocr_timeout_ms: "abc".into(),
            ..SettingsForm::default()
        };
        assert!(form.to_config().is_err());

        let form = SettingsForm {
            ocr_timeout_ms: "0".into(),
            ..SettingsForm::default()
        };
        let config = form.to_config().unwrap();
        assert!(config.validate().is_err());

        let form = SettingsForm {
            target_lang: "xx".into(),
            ..SettingsForm::default()
        };
        let config = form.to_config().unwrap();
        assert!(config.validate().is_err());

        let form = SettingsForm {
            ocr_llm_proxy_mode: "custom".into(),
            ocr_llm_proxy: "".into(),
            ..SettingsForm::default()
        };
        let config = form.to_config().unwrap();
        assert!(config.validate().is_err());

        let form = SettingsForm {
            translate_llm_proxy_mode: "custom".into(),
            translate_llm_proxy: "".into(),
            ..SettingsForm::default()
        };
        let config = form.to_config().unwrap();
        assert!(config.validate().is_err());

        let form = SettingsForm {
            panel_backend: "bogus".into(),
            ..SettingsForm::default()
        };
        assert!(form.to_config().is_err());

        let form = SettingsForm {
            copy_mode: "bogus".into(),
            ..SettingsForm::default()
        };
        assert!(form.to_config().is_err());
    }

    #[test]
    fn save_validation_failure_does_not_write_file() {
        let dir = temp_dir("invalid-save");
        let path = dir.join("config.toml");
        let original = "[translate]\ntarget_lang = \"en\"\n";
        std::fs::write(&path, original).unwrap();
        let form = SettingsForm {
            target_lang: "xx".into(),
            ..SettingsForm::default()
        };
        let err = save_form_to_path(&path, &form).unwrap_err();
        assert!(err.to_string().contains("目标语言"));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), original);
        assert!(!backup_path(&path).exists());

        let form = SettingsForm {
            ocr_timeout_ms: "not-a-number".into(),
            ..SettingsForm::default()
        };
        assert!(save_form_to_path(&path, &form).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), original);
        assert!(!backup_path(&path).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_creates_backup_and_reload_roundtrip() {
        let dir = temp_dir("save-reload");
        let path = dir.join("nested").join("config.toml");
        let mut form = SettingsForm {
            ocr_engine: "llm".into(),
            ocr_llm_model: "vision".into(),
            target_lang: "ko".into(),
            panel_backend: "gtk-window".into(),
            ..SettingsForm::default()
        };
        save_form_to_path(&path, &form).unwrap();
        assert!(path.is_file());
        assert!(!backup_path(&path).exists());

        let loaded = load_form_from_path(&path).unwrap();
        assert_eq!(loaded, form);
        let first_content = std::fs::read_to_string(&path).unwrap();

        form.ocr_lang = "en".into();
        form.translate_engine = "llm".into();
        form.translate_llm_model = "text-model".into();
        form.copy_mode = "translation".into();
        form.notify_enabled = false;
        save_form_to_path(&path, &form).unwrap();
        assert_eq!(
            std::fs::read_to_string(backup_path(&path)).unwrap(),
            first_content
        );
        let reloaded = load_form_from_path(&path).unwrap();
        assert_eq!(reloaded, form);
        assert_eq!(reloaded.to_config().unwrap(), form.to_config().unwrap());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_config_loads_default_form() {
        let dir = temp_dir("missing");
        let path = dir.join("config.toml");
        let form = load_form_from_path(&path).unwrap();
        assert_eq!(form, SettingsForm::default());
        assert_eq!(form.to_config().unwrap(), Config::default());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn serialization_roundtrip_preserves_config() {
        let config = sample_config();
        let text = serialize_config(&config).unwrap();
        let parsed = Config::from_toml_str(&text).unwrap();
        assert_eq!(parsed, config);

        let default = Config::default();
        let text = serialize_config(&default).unwrap();
        let parsed = Config::from_toml_str(&text).unwrap();
        assert_eq!(parsed, default);
        assert!(text.contains("[ocr.llm]"));
        assert!(text.contains("[translate.llm]"));
    }

    #[test]
    fn dropdown_option_mappings_cover_config_values() {
        let ocr = ocr_engine_options();
        assert_eq!(
            ocr.iter().map(|o| o.value.as_str()).collect::<Vec<_>>(),
            vec!["auto", "rapidocr_py", "llm"]
        );
        for option in &ocr {
            assert_eq!(
                parse_ocr_engine(&option.value).unwrap().as_str(),
                option.value
            );
        }
        assert!(parse_ocr_engine("bogus").is_err());

        let translate = translate_engine_options();
        assert_eq!(
            translate
                .iter()
                .map(|o| o.value.as_str())
                .collect::<Vec<_>>(),
            vec!["inherit", "google", "llm"]
        );
        for option in &translate {
            assert_eq!(
                parse_translate_engine(&option.value).unwrap().as_str(),
                option.value
            );
        }

        let langs = target_lang_options();
        assert_eq!(
            langs.iter().map(|o| o.value.as_str()).collect::<Vec<_>>(),
            TARGET_LANGS.to_vec()
        );
        for option in &langs {
            assert!(snapread_core::config::is_supported_target_lang(
                &option.value
            ));
            assert!(option.label.contains(&option.value));
        }

        let proxies = proxy_mode_options();
        assert_eq!(
            proxies.iter().map(|o| o.value.as_str()).collect::<Vec<_>>(),
            vec!["system", "direct", "custom"]
        );
        for option in &proxies {
            assert_eq!(
                parse_proxy_mode(&option.value).unwrap().as_str(),
                option.value
            );
        }
        assert!(parse_proxy_mode("bogus").is_err());

        let override_proxies = translate_llm_proxy_mode_options();
        assert_eq!(
            override_proxies
                .iter()
                .map(|o| o.value.as_str())
                .collect::<Vec<_>>(),
            vec!["", "system", "direct", "custom"]
        );
        assert_eq!(parse_optional_proxy_mode("").unwrap(), None);
        assert_eq!(parse_optional_proxy_mode("inherit").unwrap(), None);
        for option in override_proxies.iter().skip(1) {
            assert_eq!(
                parse_optional_proxy_mode(&option.value)
                    .unwrap()
                    .map(ProxyMode::as_str),
                Some(option.value.as_str())
            );
        }

        let captures = capture_backend_options();
        assert_eq!(
            captures
                .iter()
                .map(|o| o.value.as_str())
                .collect::<Vec<_>>(),
            vec!["auto", "dms", "grim", "portal", "gnome", "macos", "win", "x11"]
        );
        for option in &captures {
            assert_eq!(
                parse_capture_backend(&option.value).unwrap().as_str(),
                option.value
            );
        }

        let annotates = annotate_backend_options();
        assert_eq!(
            annotates
                .iter()
                .map(|o| o.value.as_str())
                .collect::<Vec<_>>(),
            vec!["auto", "host", "external", "builtin", "none"]
        );
        for option in &annotates {
            assert_eq!(
                parse_annotate_backend(&option.value).unwrap().as_str(),
                option.value
            );
        }

        let panels = panel_backend_options();
        assert_eq!(
            panels.iter().map(|o| o.value.as_str()).collect::<Vec<_>>(),
            vec!["auto", "gtk-layer", "gtk-window", "none"]
        );
        assert_eq!(
            parse_panel_backend("gtk-layer").unwrap(),
            PanelBackend::GtkLayer
        );
        assert_eq!(
            parse_panel_backend("gtk_layer").unwrap(),
            PanelBackend::GtkLayer
        );
        assert_eq!(
            parse_panel_backend("gtk-window").unwrap(),
            PanelBackend::GtkWindow
        );
        assert_eq!(
            parse_panel_backend("gtk_window").unwrap(),
            PanelBackend::GtkWindow
        );
        assert_eq!(parse_panel_backend("none").unwrap(), PanelBackend::None);
        assert!(parse_panel_backend("bogus").is_err());

        let copy_modes = copy_mode_options();
        assert_eq!(
            copy_modes
                .iter()
                .map(|o| o.value.as_str())
                .collect::<Vec<_>>(),
            vec!["text", "translation", "both"]
        );
        for option in &copy_modes {
            assert_eq!(
                copy_mode_to_form(parse_copy_mode(&option.value).unwrap()),
                option.value
            );
        }
        assert!(parse_copy_mode("bogus").is_err());

        let mut config = Config::default();
        config.panel.backend = PanelBackend::GtkLayer;
        assert_eq!(
            SettingsForm::from_config(&config).panel_backend,
            "gtk-layer"
        );
        config.panel.backend = PanelBackend::GtkWindow;
        assert_eq!(
            SettingsForm::from_config(&config).panel_backend,
            "gtk-window"
        );
    }
}
