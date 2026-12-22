use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct OcrLine {
    pub text: String,
    pub score: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct OcrResult {
    pub ok: bool,
    pub engine: String,
    pub ms: u64,
    pub text: String,
    pub lines: Vec<OcrLine>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Translation {
    pub original: String,
    pub translation: String,
    pub engine: String,
    pub target_lang: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptureMode {
    Region,
    Window,
    Full,
    All,
    Draw,
    Last,
    Scroll,
}

impl CaptureMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Region => "region",
            Self::Window => "window",
            Self::Full => "full",
            Self::All => "all",
            Self::Draw => "draw",
            Self::Last => "last",
            Self::Scroll => "scroll",
        }
    }

    pub fn parse(input: &str) -> crate::Result<Self> {
        match input {
            "region" => Ok(Self::Region),
            "window" => Ok(Self::Window),
            "full" => Ok(Self::Full),
            "all" => Ok(Self::All),
            "draw" => Ok(Self::Draw),
            "last" => Ok(Self::Last),
            "scroll" => Ok(Self::Scroll),
            other => Err(crate::SnapreadError::Config(format!(
                "未知抓图模式: {other}"
            ))),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CaptureRequest {
    pub mode: CaptureMode,
    pub dir: PathBuf,
    pub filename: String,
    pub annotate: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CaptureOutput {
    pub path: PathBuf,
    pub annotated: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Capabilities {
    pub available: bool,
    pub region: bool,
    pub window: bool,
    pub full: bool,
    pub scroll: bool,
    pub host_annotate: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TranslateRequest {
    pub text: String,
    pub target_lang: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PanelModel {
    pub original: String,
    pub translation: Option<String>,
    pub target_lang: String,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PanelOutcome {
    Closed,
    CopiedOriginal,
    CopiedTranslation,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ocr_result_json_shape() {
        let result = OcrResult {
            ok: true,
            engine: "rapidocr".into(),
            ms: 12,
            text: "hello\nworld".into(),
            lines: vec![
                OcrLine {
                    text: "hello".into(),
                    score: 0.9,
                },
                OcrLine {
                    text: "world".into(),
                    score: 0.8,
                },
            ],
            error: None,
            detail: None,
        };
        let value = serde_json::to_value(&result).unwrap();
        assert_eq!(value["ok"], true);
        assert_eq!(value["engine"], "rapidocr");
        assert_eq!(value["ms"], 12);
        assert_eq!(value["text"], "hello\nworld");
        assert_eq!(value["lines"][0]["text"], "hello");
        assert_eq!(value["lines"][0]["score"], 0.9);
        assert!(value.get("error").is_none());
        assert!(value.get("detail").is_none());
        let back: OcrResult = serde_json::from_value(value).unwrap();
        assert_eq!(back, result);
    }

    #[test]
    fn translation_json_shape() {
        let translation = Translation {
            original: "hello".into(),
            translation: "你好".into(),
            engine: "google".into(),
            target_lang: "zh-CN".into(),
            error: None,
        };
        let value = serde_json::to_value(&translation).unwrap();
        assert_eq!(value["original"], "hello");
        assert_eq!(value["translation"], "你好");
        assert_eq!(value["engine"], "google");
        assert_eq!(value["target_lang"], "zh-CN");
        assert!(value.get("error").is_none());
    }

    #[test]
    fn capture_mode_parse() {
        for mode in [
            CaptureMode::Region,
            CaptureMode::Window,
            CaptureMode::Full,
            CaptureMode::All,
            CaptureMode::Draw,
            CaptureMode::Last,
            CaptureMode::Scroll,
        ] {
            assert_eq!(CaptureMode::parse(mode.as_str()).unwrap(), mode);
        }
        assert!(CaptureMode::parse("bogus").is_err());
    }
}
