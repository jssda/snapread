#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    ZhCn,
    En,
}

impl Lang {
    pub fn from_code(code: &str) -> Option<Self> {
        let lower = code.to_ascii_lowercase();
        if lower.starts_with("zh") {
            Some(Self::ZhCn)
        } else if lower.starts_with("en") {
            Some(Self::En)
        } else {
            None
        }
    }

    pub fn detect(config_lang: &str, env_lang: Option<&str>) -> Self {
        if !config_lang.trim().is_empty() {
            if let Some(lang) = Self::from_code(config_lang) {
                return lang;
            }
        }
        env_lang.and_then(Self::from_code).unwrap_or(Self::En)
    }

    pub fn code(self) -> &'static str {
        match self {
            Self::ZhCn => "zh_CN",
            Self::En => "en",
        }
    }
}

pub const ZH_CN: &[(&str, &str)] = &[
    ("app.name", "snapread"),
    ("doctor.title", "snapread doctor"),
    ("doctor.desktop", "XDG_CURRENT_DESKTOP"),
    ("doctor.hyprsig", "HYPRLAND_INSTANCE_SIGNATURE"),
    ("doctor.config_path", "配置文件"),
    ("doctor.config_exists", "存在"),
    ("doctor.config_missing", "不存在（使用默认值）"),
    ("doctor.capture", "capture 后端"),
    ("doctor.capture_selected", "capture 最终选择"),
    ("doctor.capture_candidates", "capture 候选适配器"),
    ("doctor.candidate_available", "可用"),
    ("doctor.candidate_unavailable", "不可用"),
    ("doctor.annotate", "annotate 后端"),
    ("doctor.ocr", "ocr 后端"),
    ("doctor.translate", "translate 后端"),
    ("doctor.panel", "panel 后端"),
    ("doctor.deps", "依赖检查"),
    ("doctor.unavailable", "不可用"),
    ("dep.present", "存在"),
    ("dep.missing", "缺失"),
    ("config.path", "配置路径"),
    ("config.ok", "配置有效"),
    ("config.invalid", "配置无效"),
    ("selftest.title", "snapread selftest"),
    ("selftest.skipped", "未提供测试图，跳过 OCR 自检"),
    ("selftest.image", "测试图"),
    ("selftest.ocr_ok", "OCR 自检通过"),
    ("capture.canceled", "用户取消"),
    ("capture.saved", "截图已保存"),
    ("capture.annotated", "已标注"),
    ("pipeline.original", "原文"),
    ("pipeline.translation", "译文"),
    ("pipeline.translation_failed", "翻译失败（保留原文）"),
    ("pipeline.no_translation", "未启用翻译"),
    ("pipeline.summary", "流水线结果"),
    ("ocr.empty", "未识别到文字"),
    ("translate.empty", "没有可翻译的文字"),
    ("panel.title", "snapread 结果面板"),
    ("panel.ocr_engine", "OCR 引擎"),
    ("panel.translate_engine", "翻译引擎"),
    ("panel.target_lang", "目标语言"),
    ("panel.rerun", "重新识别"),
    ("panel.original", "原文"),
    ("panel.translation", "译文"),
    ("panel.copy_original", "复制原文"),
    ("panel.copy_translation", "复制译文"),
    ("panel.close", "关闭"),
    ("panel.loading", "正在识别文字…"),
    ("notify.ocr_started", "正在识别文字…"),
    ("notify.panel_failed", "结果面板启动失败"),
    ("panel.translating", "正在翻译…"),
    ("panel.error", "错误"),
    ("panel.retry", "重试"),
    ("panel.copy_failed", "复制失败"),
    ("panel.settings", "设置"),
    ("panel.settings_failed", "打开设置失败"),
    ("settings.title", "snapread 设置"),
    ("settings.section.ocr", "OCR"),
    ("settings.section.ocr_llm", "OCR LLM"),
    ("settings.section.translate", "翻译"),
    ("settings.section.capture", "抓图 / 标注"),
    ("settings.section.panel", "面板 / 其他"),
    ("settings.ocr.engine", "OCR 引擎"),
    ("settings.ocr.rapidocr_python", "rapidocr_python 路径"),
    ("settings.ocr.rapidocr_helper", "rapidocr_helper 路径"),
    ("settings.ocr.lang", "RapidOCR 语言 (lang)"),
    ("settings.ocr.timeout_ms", "OCR 超时 (ms)"),
    ("settings.llm.base_url", "base_url"),
    ("settings.llm.endpoint", "endpoint"),
    ("settings.llm.model", "model"),
    ("settings.llm.api_key_env", "API key 环境变量名"),
    ("settings.llm.proxy_mode", "代理模式"),
    ("settings.llm.proxy", "代理地址"),
    ("settings.translate.engine", "翻译引擎"),
    ("settings.translate.target_lang", "目标语言"),
    ("settings.translate.google_proxy_mode", "Google 代理模式"),
    ("settings.translate.google_proxy", "Google 代理地址"),
    (
        "settings.translate.llm_override",
        "LLM 覆盖（留空表示继承 OCR LLM）",
    ),
    (
        "settings.translate.llm_override_hint",
        "以下 LLM 覆盖项留空表示继承 OCR LLM 配置",
    ),
    (
        "settings.translate.llm_proxy_mode",
        "LLM 代理模式（继承或覆盖）",
    ),
    ("settings.capture.backend", "抓图后端"),
    ("settings.annotate.backend", "标注后端"),
    ("settings.panel.backend", "面板后端"),
    ("settings.panel.copy_mode", "自动复制模式"),
    ("settings.panel.remember_position", "记住面板位置与尺寸"),
    ("settings.notify.enabled", "启用桌面通知"),
    ("settings.general.lang", "界面语言"),
    ("settings.config_path", "配置文件"),
    ("settings.reload", "重新加载"),
    ("settings.save", "保存"),
    ("settings.saved", "已保存"),
    ("settings.reloaded", "已重新加载"),
    ("settings.save_failed", "保存失败"),
    ("settings.load_failed", "读取配置失败"),
    ("settings.proxy_inherit", "继承 OCR LLM"),
    ("settings.inherit_placeholder", "留空继承 OCR LLM"),
    (
        "doctor.settings_hint",
        "图形化设置: snapread settings（修改同一配置文件）",
    ),
    ("error.prefix", "错误"),
];

pub const EN: &[(&str, &str)] = &[
    ("app.name", "snapread"),
    ("doctor.title", "snapread doctor"),
    ("doctor.desktop", "XDG_CURRENT_DESKTOP"),
    ("doctor.hyprsig", "HYPRLAND_INSTANCE_SIGNATURE"),
    ("doctor.config_path", "config file"),
    ("doctor.config_exists", "exists"),
    ("doctor.config_missing", "missing (using defaults)"),
    ("doctor.capture", "capture backend"),
    ("doctor.capture_selected", "capture selected"),
    ("doctor.capture_candidates", "capture candidates"),
    ("doctor.candidate_available", "available"),
    ("doctor.candidate_unavailable", "unavailable"),
    ("doctor.annotate", "annotate backend"),
    ("doctor.ocr", "ocr backend"),
    ("doctor.translate", "translate backend"),
    ("doctor.panel", "panel backend"),
    ("doctor.deps", "dependencies"),
    ("doctor.unavailable", "unavailable"),
    ("dep.present", "present"),
    ("dep.missing", "missing"),
    ("config.path", "config path"),
    ("config.ok", "config valid"),
    ("config.invalid", "config invalid"),
    ("selftest.title", "snapread selftest"),
    (
        "selftest.skipped",
        "no test image provided, skipping OCR selftest",
    ),
    ("selftest.image", "test image"),
    ("selftest.ocr_ok", "OCR selftest passed"),
    ("capture.canceled", "canceled by user"),
    ("capture.saved", "screenshot saved"),
    ("capture.annotated", "annotated"),
    ("pipeline.original", "original"),
    ("pipeline.translation", "translation"),
    (
        "pipeline.translation_failed",
        "translation failed (original kept)",
    ),
    ("pipeline.no_translation", "translation disabled"),
    ("pipeline.summary", "pipeline result"),
    ("ocr.empty", "no text recognized"),
    ("translate.empty", "nothing to translate"),
    ("panel.title", "snapread result"),
    ("panel.ocr_engine", "OCR engine"),
    ("panel.translate_engine", "translate engine"),
    ("panel.target_lang", "target language"),
    ("panel.rerun", "Recognize again"),
    ("panel.original", "Original"),
    ("panel.translation", "Translation"),
    ("panel.copy_original", "Copy original"),
    ("panel.copy_translation", "Copy translation"),
    ("panel.close", "Close"),
    ("panel.loading", "Recognizing text…"),
    ("notify.ocr_started", "Recognizing text…"),
    ("notify.panel_failed", "Result panel failed to open"),
    ("panel.translating", "Translating…"),
    ("panel.error", "Error"),
    ("panel.retry", "Retry"),
    ("panel.copy_failed", "Copy failed"),
    ("panel.settings", "Settings"),
    ("panel.settings_failed", "Failed to open settings"),
    ("settings.title", "snapread settings"),
    ("settings.section.ocr", "OCR"),
    ("settings.section.ocr_llm", "OCR LLM"),
    ("settings.section.translate", "Translation"),
    ("settings.section.capture", "Capture / Annotate"),
    ("settings.section.panel", "Panel / Other"),
    ("settings.ocr.engine", "OCR engine"),
    ("settings.ocr.rapidocr_python", "rapidocr_python path"),
    ("settings.ocr.rapidocr_helper", "rapidocr_helper path"),
    ("settings.ocr.lang", "RapidOCR language (lang)"),
    ("settings.ocr.timeout_ms", "OCR timeout (ms)"),
    ("settings.llm.base_url", "base_url"),
    ("settings.llm.endpoint", "endpoint"),
    ("settings.llm.model", "model"),
    ("settings.llm.api_key_env", "API key env var"),
    ("settings.llm.proxy_mode", "Proxy mode"),
    ("settings.llm.proxy", "Proxy URL"),
    ("settings.translate.engine", "Translate engine"),
    ("settings.translate.target_lang", "Target language"),
    ("settings.translate.google_proxy_mode", "Google proxy mode"),
    ("settings.translate.google_proxy", "Google proxy URL"),
    (
        "settings.translate.llm_override",
        "LLM override (empty inherits OCR LLM)",
    ),
    (
        "settings.translate.llm_override_hint",
        "Leave the LLM override fields empty to inherit OCR LLM settings",
    ),
    (
        "settings.translate.llm_proxy_mode",
        "LLM proxy mode (inherit or override)",
    ),
    ("settings.capture.backend", "Capture backend"),
    ("settings.annotate.backend", "Annotate backend"),
    ("settings.panel.backend", "Panel backend"),
    ("settings.panel.copy_mode", "Auto copy mode"),
    (
        "settings.panel.remember_position",
        "Remember panel position and size",
    ),
    ("settings.notify.enabled", "Enable desktop notifications"),
    ("settings.general.lang", "UI language"),
    ("settings.config_path", "Config file"),
    ("settings.reload", "Reload"),
    ("settings.save", "Save"),
    ("settings.saved", "Saved"),
    ("settings.reloaded", "Reloaded"),
    ("settings.save_failed", "Save failed"),
    ("settings.load_failed", "Failed to load config"),
    ("settings.proxy_inherit", "Inherit OCR LLM"),
    ("settings.inherit_placeholder", "empty inherits OCR LLM"),
    (
        "doctor.settings_hint",
        "settings UI: snapread settings (edits the same config file)",
    ),
    ("error.prefix", "error"),
];

pub fn tr(lang: Lang, key: &'static str) -> &'static str {
    let table = match lang {
        Lang::ZhCn => ZH_CN,
        Lang::En => EN,
    };
    table
        .iter()
        .find(|(k, _)| *k == key)
        .map(|(_, v)| *v)
        .unwrap_or(key)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zh_and_en_tables_have_same_keys() {
        assert_eq!(ZH_CN.len(), EN.len());
        for (key, _) in ZH_CN {
            assert!(
                EN.iter().any(|(en_key, _)| en_key == key),
                "missing en key {key}"
            );
        }
        for (key, _) in EN {
            assert!(
                ZH_CN.iter().any(|(zh_key, _)| zh_key == key),
                "missing zh key {key}"
            );
        }
    }

    #[test]
    fn detect_language() {
        assert_eq!(Lang::detect("zh_CN", Some("en_US.UTF-8")), Lang::ZhCn);
        assert_eq!(Lang::detect("en", Some("zh_CN.UTF-8")), Lang::En);
        assert_eq!(Lang::detect("", Some("zh_CN.UTF-8")), Lang::ZhCn);
        assert_eq!(Lang::detect("", Some("en_US.UTF-8")), Lang::En);
        assert_eq!(Lang::detect("", Some("fr_FR.UTF-8")), Lang::En);
        assert_eq!(Lang::detect("", None), Lang::En);
    }

    #[test]
    fn tr_lookup() {
        assert_eq!(tr(Lang::ZhCn, "pipeline.original"), "原文");
        assert_eq!(tr(Lang::En, "pipeline.original"), "original");
        assert_eq!(tr(Lang::En, "unknown.key"), "unknown.key");
    }
}
