use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

use crate::model::LangOption;

pub const TARGET_LANGS: [&str; 12] = [
    "zh-CN", "zh-TW", "en", "ja", "ko", "fr", "de", "es", "ru", "pt", "it", "ar",
];

pub const TARGET_LANG_OPTIONS: [(&str, &str); 12] = [
    ("zh-CN", "简体中文"),
    ("zh-TW", "繁體中文"),
    ("en", "English"),
    ("ja", "日本語"),
    ("ko", "한국어"),
    ("fr", "Français"),
    ("de", "Deutsch"),
    ("es", "Español"),
    ("ru", "Русский"),
    ("pt", "Português"),
    ("it", "Italiano"),
    ("ar", "العربية"),
];

pub fn is_supported_target_lang(lang: &str) -> bool {
    TARGET_LANGS.contains(&lang)
}

pub fn target_lang_options() -> Vec<LangOption> {
    TARGET_LANG_OPTIONS
        .iter()
        .map(|(code, label)| LangOption {
            code: (*code).to_string(),
            label: (*label).to_string(),
        })
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum CaptureBackendKind {
    #[default]
    Auto,
    Dms,
    Grim,
    Portal,
    Gnome,
    Macos,
    Win,
    X11,
}

impl CaptureBackendKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Dms => "dms",
            Self::Grim => "grim",
            Self::Portal => "portal",
            Self::Gnome => "gnome",
            Self::Macos => "macos",
            Self::Win => "win",
            Self::X11 => "x11",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum AnnotateBackendKind {
    #[default]
    Auto,
    Host,
    External,
    Builtin,
    None,
}

impl AnnotateBackendKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Host => "host",
            Self::External => "external",
            Self::Builtin => "builtin",
            Self::None => "none",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AnnotateStep {
    Host,
    External,
    Builtin,
    None,
}

impl AnnotateStep {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Host => "host",
            Self::External => "external",
            Self::Builtin => "builtin",
            Self::None => "none",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum OcrEngineKind {
    #[default]
    Auto,
    #[serde(rename = "rapidocr_py")]
    RapidOcrPy,
    Llm,
}

impl OcrEngineKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::RapidOcrPy => "rapidocr_py",
            Self::Llm => "llm",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum TranslateEngineKind {
    #[default]
    Inherit,
    Google,
    Llm,
}

impl TranslateEngineKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Inherit => "inherit",
            Self::Google => "google",
            Self::Llm => "llm",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ProxyMode {
    #[default]
    System,
    Direct,
    Custom,
}

impl ProxyMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Direct => "direct",
            Self::Custom => "custom",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum PanelBackend {
    #[default]
    #[serde(rename = "auto")]
    Auto,
    #[serde(rename = "gtk_layer", alias = "gtk-layer")]
    GtkLayer,
    #[serde(rename = "gtk_window", alias = "gtk-window")]
    GtkWindow,
    #[serde(rename = "none")]
    None,
}

impl PanelBackend {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::GtkLayer => "gtk_layer",
            Self::GtkWindow => "gtk_window",
            Self::None => "none",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum CopyMode {
    Text,
    Translation,
    #[default]
    Both,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct CaptureConfig {
    pub backend: CaptureBackendKind,
    pub annotate_mode: bool,
}

impl Default for CaptureConfig {
    fn default() -> Self {
        Self {
            backend: CaptureBackendKind::Auto,
            annotate_mode: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct AnnotateConfig {
    pub backend: AnnotateBackendKind,
    pub order: Vec<AnnotateStep>,
    pub external_command: String,
}

impl Default for AnnotateConfig {
    fn default() -> Self {
        Self {
            backend: AnnotateBackendKind::Auto,
            order: vec![
                AnnotateStep::Builtin,
                AnnotateStep::Host,
                AnnotateStep::External,
            ],
            external_command: "satty --filename {in} --output-filename {out} --fullscreen".into(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct LlmConfig {
    pub base_url: String,
    pub endpoint: String,
    pub model: String,
    pub api_key_env: String,
    pub proxy_mode: ProxyMode,
    pub proxy: String,
    pub timeout_ms: u64,
    pub max_tokens: u32,
    pub disable_thinking: bool,
}

impl Default for LlmConfig {
    fn default() -> Self {
        Self {
            base_url: "https://api.deepseek.com".into(),
            endpoint: "/chat/completions".into(),
            model: String::new(),
            api_key_env: "DEEPSEEK_API_KEY".into(),
            proxy_mode: ProxyMode::System,
            proxy: String::new(),
            timeout_ms: 60_000,
            max_tokens: 4096,
            disable_thinking: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(default)]
pub struct LlmOverride {
    pub base_url: Option<String>,
    pub endpoint: Option<String>,
    pub model: Option<String>,
    pub api_key_env: Option<String>,
    pub proxy_mode: Option<ProxyMode>,
    pub proxy: Option<String>,
    pub timeout_ms: Option<u64>,
    pub max_tokens: Option<u32>,
    pub disable_thinking: Option<bool>,
}

impl LlmOverride {
    pub fn resolve(&self, base: &LlmConfig) -> LlmConfig {
        LlmConfig {
            base_url: self
                .base_url
                .clone()
                .unwrap_or_else(|| base.base_url.clone()),
            endpoint: self
                .endpoint
                .clone()
                .unwrap_or_else(|| base.endpoint.clone()),
            model: self.model.clone().unwrap_or_else(|| base.model.clone()),
            api_key_env: self
                .api_key_env
                .clone()
                .unwrap_or_else(|| base.api_key_env.clone()),
            proxy_mode: self.proxy_mode.unwrap_or(base.proxy_mode),
            proxy: self.proxy.clone().unwrap_or_else(|| base.proxy.clone()),
            timeout_ms: self.timeout_ms.unwrap_or(base.timeout_ms),
            max_tokens: self.max_tokens.unwrap_or(base.max_tokens),
            disable_thinking: self.disable_thinking.unwrap_or(base.disable_thinking),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct OcrConfig {
    pub engine: OcrEngineKind,
    pub order: Vec<OcrEngineKind>,
    pub rapidocr_python: String,
    pub rapidocr_helper: String,
    pub lang: String,
    pub timeout_ms: u64,
    pub llm: LlmConfig,
}

impl Default for OcrConfig {
    fn default() -> Self {
        Self {
            engine: OcrEngineKind::RapidOcrPy,
            order: vec![OcrEngineKind::RapidOcrPy, OcrEngineKind::Llm],
            rapidocr_python: "~/.local/share/snapread/venv/bin/python".into(),
            rapidocr_helper: "~/.local/share/snapread/ocr_helper.py".into(),
            lang: "ch".into(),
            timeout_ms: 20_000,
            llm: LlmConfig::default(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct GoogleConfig {
    pub proxy_mode: ProxyMode,
    pub proxy: String,
    pub timeout_ms: u64,
}

impl Default for GoogleConfig {
    fn default() -> Self {
        Self {
            proxy_mode: ProxyMode::System,
            proxy: String::new(),
            timeout_ms: 30_000,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct TranslateConfig {
    pub engine: TranslateEngineKind,
    pub target_lang: String,
    pub google: GoogleConfig,
    pub llm: LlmOverride,
}

impl Default for TranslateConfig {
    fn default() -> Self {
        Self {
            engine: TranslateEngineKind::Inherit,
            target_lang: "zh-CN".into(),
            google: GoogleConfig::default(),
            llm: LlmOverride::default(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct PanelConfig {
    pub backend: PanelBackend,
    pub remember_position: bool,
    pub copy_mode: CopyMode,
}

impl Default for PanelConfig {
    fn default() -> Self {
        Self {
            backend: PanelBackend::Auto,
            remember_position: true,
            copy_mode: CopyMode::Both,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct NotifyConfig {
    pub enabled: bool,
}

impl Default for NotifyConfig {
    fn default() -> Self {
        Self { enabled: true }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(default)]
pub struct GeneralConfig {
    pub lang: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(default)]
pub struct Config {
    pub capture: CaptureConfig,
    pub annotate: AnnotateConfig,
    pub ocr: OcrConfig,
    pub translate: TranslateConfig,
    pub panel: PanelConfig,
    pub notify: NotifyConfig,
    pub general: GeneralConfig,
}

impl Config {
    pub fn from_toml_str(input: &str) -> crate::Result<Self> {
        let cfg: Self = toml::from_str(input)
            .map_err(|err| crate::SnapreadError::Config(format!("TOML 解析失败: {err}")))?;
        cfg.validate()?;
        Ok(cfg)
    }

    pub fn validate(&self) -> crate::Result<()> {
        if !is_supported_target_lang(&self.translate.target_lang) {
            return Err(crate::SnapreadError::Config(format!(
                "不支持的目标语言 {}，可选: {}",
                self.translate.target_lang,
                TARGET_LANGS.join(", ")
            )));
        }
        if self.ocr.timeout_ms == 0 {
            return Err(crate::SnapreadError::Config(
                "ocr.timeout_ms 必须大于 0".into(),
            ));
        }
        if self.ocr.llm.timeout_ms == 0 {
            return Err(crate::SnapreadError::Config(
                "ocr.llm.timeout_ms 必须大于 0".into(),
            ));
        }
        if self.ocr.llm.max_tokens == 0 {
            return Err(crate::SnapreadError::Config(
                "ocr.llm.max_tokens 必须大于 0".into(),
            ));
        }
        if self.translate.google.timeout_ms == 0 {
            return Err(crate::SnapreadError::Config(
                "translate.google.timeout_ms 必须大于 0".into(),
            ));
        }
        if self.ocr.order.contains(&OcrEngineKind::Auto) {
            return Err(crate::SnapreadError::Config(
                "ocr.order 不能包含 auto".into(),
            ));
        }
        if self.annotate.order.is_empty() {
            return Err(crate::SnapreadError::Config(
                "annotate.order 不能为空".into(),
            ));
        }
        if self.annotate.backend == AnnotateBackendKind::External
            && self.annotate.external_command.trim().is_empty()
        {
            return Err(crate::SnapreadError::Config(
                "annotate.backend=external 时 external_command 不能为空".into(),
            ));
        }
        if self.ocr.llm.proxy_mode == ProxyMode::Custom && self.ocr.llm.proxy.trim().is_empty() {
            return Err(crate::SnapreadError::Config(
                "ocr.llm.proxy_mode=custom 时 proxy 不能为空".into(),
            ));
        }
        if self.translate.google.proxy_mode == ProxyMode::Custom
            && self.translate.google.proxy.trim().is_empty()
        {
            return Err(crate::SnapreadError::Config(
                "translate.google.proxy_mode=custom 时 proxy 不能为空".into(),
            ));
        }
        if let Some(ProxyMode::Custom) = self.translate.llm.proxy_mode {
            if self
                .translate
                .llm
                .proxy
                .as_deref()
                .unwrap_or("")
                .trim()
                .is_empty()
            {
                return Err(crate::SnapreadError::Config(
                    "translate.llm.proxy_mode=custom 时 proxy 不能为空".into(),
                ));
            }
        }
        Ok(())
    }

    pub fn translate_llm_config(&self) -> LlmConfig {
        self.translate.llm.resolve(&self.ocr.llm)
    }
}

fn non_empty_env(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|value| !value.is_empty())
}

pub fn config_path_from(xdg_config_home: Option<&str>, home: Option<&str>) -> PathBuf {
    if let Some(xdg) = xdg_config_home.filter(|v| !v.is_empty()) {
        return Path::new(xdg).join("snapread").join("config.toml");
    }
    let home = home.unwrap_or("");
    Path::new(home)
        .join(".config")
        .join("snapread")
        .join("config.toml")
}

pub fn state_path_from(xdg_state_home: Option<&str>, home: Option<&str>) -> PathBuf {
    if let Some(xdg) = xdg_state_home.filter(|v| !v.is_empty()) {
        return Path::new(xdg).join("snapread").join("state.json");
    }
    let home = home.unwrap_or("");
    Path::new(home)
        .join(".local")
        .join("state")
        .join("snapread")
        .join("state.json")
}

pub fn env_config_path() -> PathBuf {
    let xdg = non_empty_env("XDG_CONFIG_HOME");
    let home = non_empty_env("HOME");
    config_path_from(xdg.as_deref(), home.as_deref())
}

pub fn env_state_path() -> PathBuf {
    let xdg = non_empty_env("XDG_STATE_HOME");
    let home = non_empty_env("HOME");
    state_path_from(xdg.as_deref(), home.as_deref())
}

pub fn load_from_path(path: &Path) -> crate::Result<Config> {
    match std::fs::read_to_string(path) {
        Ok(content) => Config::from_toml_str(&content),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            let cfg = Config::default();
            cfg.validate()?;
            Ok(cfg)
        }
        Err(err) => Err(crate::SnapreadError::io(
            format!("读取配置失败: {}", path.display()),
            err,
        )),
    }
}

pub fn load() -> crate::Result<Config> {
    load_from_path(&env_config_path())
}

pub fn expand_tilde_with_home(input: &str, home: Option<&str>) -> PathBuf {
    if input == "~" {
        if let Some(home) = home {
            return PathBuf::from(home);
        }
        return PathBuf::from(input);
    }
    if let Some(rest) = input.strip_prefix("~/") {
        if let Some(home) = home {
            return Path::new(home).join(rest);
        }
    }
    PathBuf::from(input)
}

pub fn expand_tilde(input: &str) -> PathBuf {
    let home = non_empty_env("HOME");
    expand_tilde_with_home(input, home.as_deref())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_matches_plan() {
        let cfg = Config::default();
        assert_eq!(cfg.capture.backend, CaptureBackendKind::Auto);
        assert!(!cfg.capture.annotate_mode);
        assert_eq!(cfg.annotate.backend, AnnotateBackendKind::Auto);
        assert_eq!(
            cfg.annotate.order,
            vec![
                AnnotateStep::Builtin,
                AnnotateStep::Host,
                AnnotateStep::External,
            ]
        );
        assert_eq!(
            cfg.annotate.external_command,
            "satty --filename {in} --output-filename {out} --fullscreen"
        );
        assert_eq!(cfg.ocr.engine, OcrEngineKind::RapidOcrPy);
        assert_eq!(
            cfg.ocr.rapidocr_python,
            "~/.local/share/snapread/venv/bin/python"
        );
        assert_eq!(
            cfg.ocr.rapidocr_helper,
            "~/.local/share/snapread/ocr_helper.py"
        );
        assert_eq!(cfg.ocr.lang, "ch");
        assert_eq!(cfg.ocr.timeout_ms, 20_000);
        assert_eq!(cfg.ocr.llm.base_url, "https://api.deepseek.com");
        assert_eq!(cfg.ocr.llm.endpoint, "/chat/completions");
        assert_eq!(cfg.ocr.llm.model, "");
        assert_eq!(cfg.ocr.llm.api_key_env, "DEEPSEEK_API_KEY");
        assert_eq!(cfg.ocr.llm.proxy_mode, ProxyMode::System);
        assert_eq!(cfg.translate.engine, TranslateEngineKind::Inherit);
        assert_eq!(cfg.translate.target_lang, "zh-CN");
        assert_eq!(cfg.translate.google.proxy_mode, ProxyMode::System);
        assert_eq!(cfg.panel.backend, PanelBackend::Auto);
        assert!(cfg.panel.remember_position);
        assert_eq!(cfg.panel.copy_mode, CopyMode::Both);
        assert!(cfg.notify.enabled);
        assert_eq!(cfg.general.lang, "");
        cfg.validate().unwrap();
    }

    #[test]
    fn parse_custom_config_and_inherit_llm() {
        let input = r#"
[capture]
backend = "dms"

[annotate]
backend = "external"
order = ["external", "host"]
external_command = "my-annotate {in} {out}"

[ocr]
engine = "llm"
rapidocr_python = "/opt/py"
timeout_ms = 5000
[ocr.llm]
base_url = "http://127.0.0.1:9000/v1"
model = "vision-model"
api_key_env = "MY_KEY"
proxy_mode = "custom"
proxy = "http://127.0.0.1:12334"

[translate]
engine = "inherit"
target_lang = "ja"
[translate.google]
proxy_mode = "direct"
[translate.llm]
model = "text-model"
"#;
        let cfg = Config::from_toml_str(input).unwrap();
        assert_eq!(cfg.capture.backend, CaptureBackendKind::Dms);
        assert_eq!(cfg.annotate.backend, AnnotateBackendKind::External);
        assert_eq!(
            cfg.annotate.order,
            vec![AnnotateStep::External, AnnotateStep::Host]
        );
        assert_eq!(cfg.ocr.engine, OcrEngineKind::Llm);
        assert_eq!(cfg.ocr.rapidocr_python, "/opt/py");
        assert_eq!(cfg.ocr.timeout_ms, 5000);
        assert_eq!(cfg.ocr.llm.base_url, "http://127.0.0.1:9000/v1");
        assert_eq!(cfg.ocr.llm.model, "vision-model");
        assert_eq!(cfg.ocr.llm.api_key_env, "MY_KEY");
        assert_eq!(cfg.ocr.llm.proxy_mode, ProxyMode::Custom);
        assert_eq!(cfg.ocr.llm.proxy, "http://127.0.0.1:12334");
        assert_eq!(cfg.translate.target_lang, "ja");
        assert_eq!(cfg.translate.google.proxy_mode, ProxyMode::Direct);
        let resolved = cfg.translate_llm_config();
        assert_eq!(resolved.base_url, "http://127.0.0.1:9000/v1");
        assert_eq!(resolved.model, "text-model");
        assert_eq!(resolved.api_key_env, "MY_KEY");
        assert_eq!(resolved.proxy_mode, ProxyMode::Custom);
        assert_eq!(resolved.proxy, "http://127.0.0.1:12334");
    }

    #[test]
    fn empty_translate_llm_section_inherits_ocr_llm() {
        let input = r#"
[ocr.llm]
base_url = "http://example.test"
model = "m"
api_key_env = "K"

[translate.llm]
"#;
        let cfg = Config::from_toml_str(input).unwrap();
        let resolved = cfg.translate_llm_config();
        assert_eq!(resolved.base_url, "http://example.test");
        assert_eq!(resolved.model, "m");
        assert_eq!(resolved.api_key_env, "K");
    }

    #[test]
    fn invalid_config_is_rejected() {
        assert!(Config::from_toml_str("[translate]\ntarget_lang = \"xx\"").is_err());
        assert!(Config::from_toml_str("[capture]\nbackend = \"nope\"").is_err());
        assert!(Config::from_toml_str(
            "[annotate]\nbackend = \"external\"\nexternal_command = \"\""
        )
        .is_err());
        assert!(Config::from_toml_str("[annotate]\norder = []").is_err());
        assert!(Config::from_toml_str("[ocr]\norder = [\"auto\"]").is_err());
        assert!(Config::from_toml_str("[ocr]\ntimeout_ms = 0").is_err());
        assert!(
            Config::from_toml_str("[translate.google]\nproxy_mode = \"custom\"\nproxy = \"\"")
                .is_err()
        );
    }

    #[test]
    fn capture_backend_kind_parses_all_plan_values() {
        let cases = [
            ("auto", CaptureBackendKind::Auto),
            ("dms", CaptureBackendKind::Dms),
            ("grim", CaptureBackendKind::Grim),
            ("portal", CaptureBackendKind::Portal),
            ("gnome", CaptureBackendKind::Gnome),
            ("macos", CaptureBackendKind::Macos),
            ("win", CaptureBackendKind::Win),
            ("x11", CaptureBackendKind::X11),
        ];
        for (text, kind) in cases {
            let input = format!("[capture]\nbackend = \"{text}\"\n");
            let cfg = Config::from_toml_str(&input).unwrap();
            assert_eq!(cfg.capture.backend, kind);
            assert_eq!(kind.as_str(), text);
        }
    }

    #[test]
    fn missing_file_returns_defaults() {
        let path = std::path::Path::new("/nonexistent/snapread/config.toml");
        let cfg = load_from_path(path).unwrap();
        assert_eq!(cfg, Config::default());
    }

    #[test]
    fn xdg_paths() {
        assert_eq!(
            config_path_from(Some("/tmp/xdg"), Some("/home/u")),
            PathBuf::from("/tmp/xdg/snapread/config.toml")
        );
        assert_eq!(
            config_path_from(None, Some("/home/u")),
            PathBuf::from("/home/u/.config/snapread/config.toml")
        );
        assert_eq!(
            config_path_from(Some(""), Some("/home/u")),
            PathBuf::from("/home/u/.config/snapread/config.toml")
        );
        assert_eq!(
            state_path_from(Some("/tmp/state"), Some("/home/u")),
            PathBuf::from("/tmp/state/snapread/state.json")
        );
        assert_eq!(
            state_path_from(None, Some("/home/u")),
            PathBuf::from("/home/u/.local/state/snapread/state.json")
        );
    }

    #[test]
    fn tilde_expansion() {
        assert_eq!(
            expand_tilde_with_home("~/a/b", Some("/home/u")),
            PathBuf::from("/home/u/a/b")
        );
        assert_eq!(
            expand_tilde_with_home("~", Some("/home/u")),
            PathBuf::from("/home/u")
        );
        assert_eq!(
            expand_tilde_with_home("/abs/path", Some("/home/u")),
            PathBuf::from("/abs/path")
        );
        assert_eq!(
            expand_tilde_with_home("~other/x", Some("/home/u")),
            PathBuf::from("~other/x")
        );
    }

    #[test]
    fn target_lang_list() {
        assert_eq!(TARGET_LANGS.len(), 12);
        for lang in TARGET_LANGS {
            assert!(is_supported_target_lang(lang));
        }
        assert!(!is_supported_target_lang("xx"));
        let options = target_lang_options();
        assert_eq!(options.len(), 12);
        for (option, code) in options.iter().zip(TARGET_LANGS) {
            assert_eq!(option.code, code);
            assert!(!option.label.trim().is_empty());
        }
    }

    #[test]
    fn panel_backend_accepts_both_spellings() {
        let snake = Config::from_toml_str("[panel]\nbackend = \"gtk_layer\"\n").unwrap();
        assert_eq!(snake.panel.backend, PanelBackend::GtkLayer);
        assert_eq!(snake.panel.backend.as_str(), "gtk_layer");
        let layer_kebab = Config::from_toml_str("[panel]\nbackend = \"gtk-layer\"\n").unwrap();
        assert_eq!(layer_kebab.panel.backend, PanelBackend::GtkLayer);
        let window_snake = Config::from_toml_str("[panel]\nbackend = \"gtk_window\"\n").unwrap();
        assert_eq!(window_snake.panel.backend, PanelBackend::GtkWindow);
        let kebab = Config::from_toml_str("[panel]\nbackend = \"gtk-window\"\n").unwrap();
        assert_eq!(kebab.panel.backend, PanelBackend::GtkWindow);
        let auto = Config::from_toml_str("[panel]\nbackend = \"auto\"\n").unwrap();
        assert_eq!(auto.panel.backend, PanelBackend::Auto);
        let none = Config::from_toml_str("[panel]\nbackend = \"none\"\n").unwrap();
        assert_eq!(none.panel.backend, PanelBackend::None);
        assert!(Config::from_toml_str("[panel]\nbackend = \"bogus\"\n").is_err());
    }
}
