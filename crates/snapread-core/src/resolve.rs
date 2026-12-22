use crate::config::{
    AnnotateBackendKind, AnnotateStep, CaptureBackendKind, OcrEngineKind, TranslateEngineKind,
};
use crate::{Result, SnapreadError};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptureKind {
    Dms,
}

impl CaptureKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Dms => "dms",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnnotateChoice {
    Host,
    External,
    Builtin,
    None,
}

impl AnnotateChoice {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Host => "host",
            Self::External => "external",
            Self::Builtin => "builtin",
            Self::None => "none",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OcrChoice {
    RapidOcrPy,
    Llm,
}

impl OcrChoice {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::RapidOcrPy => "rapidocr_py",
            Self::Llm => "llm",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TranslateChoice {
    Google,
    Llm,
}

impl TranslateChoice {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Google => "google",
            Self::Llm => "llm",
        }
    }
}

pub fn resolve_capture(configured: CaptureBackendKind, dms_available: bool) -> Result<CaptureKind> {
    match configured {
        CaptureBackendKind::Auto => {
            if dms_available {
                Ok(CaptureKind::Dms)
            } else {
                Err(SnapreadError::Unavailable(
                    "没有可用的抓图后端（M1 仅实现 capture-dms）".into(),
                ))
            }
        }
        CaptureBackendKind::Dms => {
            if dms_available {
                Ok(CaptureKind::Dms)
            } else {
                Err(SnapreadError::Unavailable(
                    "capture-dms 不可用：需要 dms 命令且运行于 Hyprland/DMS 支持的合成器".into(),
                ))
            }
        }
        other => Err(SnapreadError::Unavailable(format!(
            "抓图后端 {} 在 M1 尚未实现",
            other.as_str()
        ))),
    }
}

pub fn resolve_annotate(
    backend: AnnotateBackendKind,
    order: &[AnnotateStep],
    host_available: bool,
    external_available: bool,
) -> Result<AnnotateChoice> {
    match backend {
        AnnotateBackendKind::Auto => {
            for step in order {
                match step {
                    AnnotateStep::Host if host_available => return Ok(AnnotateChoice::Host),
                    AnnotateStep::External if external_available => {
                        return Ok(AnnotateChoice::External)
                    }
                    AnnotateStep::None => return Ok(AnnotateChoice::None),
                    _ => {}
                }
            }
            Ok(AnnotateChoice::None)
        }
        AnnotateBackendKind::Host => {
            if host_available {
                Ok(AnnotateChoice::Host)
            } else {
                Err(SnapreadError::Unavailable(
                    "宿主标注不可用：当前抓图后端或模式不支持宿主标注".into(),
                ))
            }
        }
        AnnotateBackendKind::External => {
            if external_available {
                Ok(AnnotateChoice::External)
            } else {
                Err(SnapreadError::Unavailable(
                    "外部标注命令不可用：请检查 annotate.external_command".into(),
                ))
            }
        }
        AnnotateBackendKind::Builtin => Ok(AnnotateChoice::Builtin),
        AnnotateBackendKind::None => Ok(AnnotateChoice::None),
    }
}

pub fn resolve_ocr(
    engine: OcrEngineKind,
    order: &[OcrEngineKind],
    rapidocr_available: bool,
    llm_configured: bool,
) -> Result<OcrChoice> {
    match engine {
        OcrEngineKind::RapidOcrPy => Ok(OcrChoice::RapidOcrPy),
        OcrEngineKind::Llm => Ok(OcrChoice::Llm),
        OcrEngineKind::Auto => {
            for item in order {
                match item {
                    OcrEngineKind::RapidOcrPy if rapidocr_available => {
                        return Ok(OcrChoice::RapidOcrPy)
                    }
                    OcrEngineKind::Llm if llm_configured => return Ok(OcrChoice::Llm),
                    _ => {}
                }
            }
            Err(SnapreadError::Unavailable("没有可用的 OCR 引擎".into()))
        }
    }
}

pub fn resolve_translate(engine: TranslateEngineKind, ocr_is_llm: bool) -> TranslateChoice {
    match engine {
        TranslateEngineKind::Google => TranslateChoice::Google,
        TranslateEngineKind::Llm => TranslateChoice::Llm,
        TranslateEngineKind::Inherit => {
            if ocr_is_llm {
                TranslateChoice::Llm
            } else {
                TranslateChoice::Google
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capture_resolution_matrix() {
        assert_eq!(
            resolve_capture(CaptureBackendKind::Auto, true).unwrap(),
            CaptureKind::Dms
        );
        assert!(resolve_capture(CaptureBackendKind::Auto, false).is_err());
        assert_eq!(
            resolve_capture(CaptureBackendKind::Dms, true).unwrap(),
            CaptureKind::Dms
        );
        assert!(resolve_capture(CaptureBackendKind::Dms, false).is_err());
        for kind in [
            CaptureBackendKind::Grim,
            CaptureBackendKind::Portal,
            CaptureBackendKind::Gnome,
            CaptureBackendKind::Macos,
            CaptureBackendKind::Win,
            CaptureBackendKind::X11,
        ] {
            assert!(resolve_capture(kind, true).is_err());
        }
    }

    #[test]
    fn annotate_resolution_matrix() {
        let order = vec![
            AnnotateStep::Host,
            AnnotateStep::External,
            AnnotateStep::Builtin,
        ];

        assert_eq!(
            resolve_annotate(AnnotateBackendKind::Auto, &order, true, true).unwrap(),
            AnnotateChoice::Host
        );
        assert_eq!(
            resolve_annotate(AnnotateBackendKind::Auto, &order, false, true).unwrap(),
            AnnotateChoice::External
        );
        assert_eq!(
            resolve_annotate(AnnotateBackendKind::Auto, &order, false, false).unwrap(),
            AnnotateChoice::None
        );
        assert_eq!(
            resolve_annotate(AnnotateBackendKind::Auto, &order, true, false).unwrap(),
            AnnotateChoice::Host
        );

        let external_first = vec![AnnotateStep::External, AnnotateStep::Host];
        assert_eq!(
            resolve_annotate(AnnotateBackendKind::Auto, &external_first, true, true).unwrap(),
            AnnotateChoice::External
        );

        let none_order = vec![AnnotateStep::None, AnnotateStep::Host];
        assert_eq!(
            resolve_annotate(AnnotateBackendKind::Auto, &none_order, true, true).unwrap(),
            AnnotateChoice::None
        );

        assert_eq!(
            resolve_annotate(AnnotateBackendKind::Host, &order, true, true).unwrap(),
            AnnotateChoice::Host
        );
        assert!(resolve_annotate(AnnotateBackendKind::Host, &order, false, true).is_err());

        assert_eq!(
            resolve_annotate(AnnotateBackendKind::External, &order, true, true).unwrap(),
            AnnotateChoice::External
        );
        assert!(resolve_annotate(AnnotateBackendKind::External, &order, true, false).is_err());

        assert_eq!(
            resolve_annotate(AnnotateBackendKind::Builtin, &order, true, true).unwrap(),
            AnnotateChoice::Builtin
        );
        assert_eq!(
            resolve_annotate(AnnotateBackendKind::None, &order, true, true).unwrap(),
            AnnotateChoice::None
        );
    }

    #[test]
    fn ocr_resolution_matrix() {
        let order = vec![OcrEngineKind::RapidOcrPy, OcrEngineKind::Llm];
        assert_eq!(
            resolve_ocr(OcrEngineKind::RapidOcrPy, &order, false, false).unwrap(),
            OcrChoice::RapidOcrPy
        );
        assert_eq!(
            resolve_ocr(OcrEngineKind::Llm, &order, false, false).unwrap(),
            OcrChoice::Llm
        );
        assert_eq!(
            resolve_ocr(OcrEngineKind::Auto, &order, true, false).unwrap(),
            OcrChoice::RapidOcrPy
        );
        assert_eq!(
            resolve_ocr(OcrEngineKind::Auto, &order, false, true).unwrap(),
            OcrChoice::Llm
        );
        assert!(resolve_ocr(OcrEngineKind::Auto, &order, false, false).is_err());
    }

    #[test]
    fn translate_resolution_matrix() {
        assert_eq!(
            resolve_translate(TranslateEngineKind::Google, true),
            TranslateChoice::Google
        );
        assert_eq!(
            resolve_translate(TranslateEngineKind::Llm, false),
            TranslateChoice::Llm
        );
        assert_eq!(
            resolve_translate(TranslateEngineKind::Inherit, true),
            TranslateChoice::Llm
        );
        assert_eq!(
            resolve_translate(TranslateEngineKind::Inherit, false),
            TranslateChoice::Google
        );
    }
}
