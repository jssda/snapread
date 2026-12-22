use crate::model::{CaptureOutput, CaptureRequest, OcrResult, TranslateRequest, Translation};
use crate::traits::{AnnotateBackend, CaptureBackend, OcrEngine, TranslateEngine};
use crate::{Result, SnapreadError};
use std::path::Path;
use std::time::Instant;

#[derive(Debug, Clone)]
pub struct PipelineOutput {
    pub capture: CaptureOutput,
    pub ocr: OcrResult,
    pub translation: Option<Translation>,
    pub translation_error: Option<String>,
    pub total_ms: u64,
}

pub struct PipelineRequest<'a> {
    pub capture: &'a dyn CaptureBackend,
    pub capture_request: CaptureRequest,
    pub annotate: Option<&'a dyn AnnotateBackend>,
    pub ocr: &'a dyn OcrEngine,
    pub translate: Option<&'a dyn TranslateEngine>,
    pub combined_translate: bool,
    pub target_lang: String,
}

#[derive(Debug, Clone)]
pub struct OcrTranslateOutput {
    pub ocr: OcrResult,
    pub translation: Option<Translation>,
    pub translation_error: Option<String>,
    pub total_ms: u64,
}

pub fn run_ocr_translate(
    image: &Path,
    ocr: &dyn OcrEngine,
    translate: Option<&dyn TranslateEngine>,
    combined_translate: bool,
    target_lang: &str,
) -> Result<OcrTranslateOutput> {
    let started = Instant::now();
    let mut translation = None;
    let mut translation_error = None;

    if let Some(translator) = translate {
        if combined_translate {
            if let Some((ocr_result, combined_translation)) =
                ocr.recognize_with_translation(image, target_lang)?
            {
                return Ok(OcrTranslateOutput {
                    ocr: ocr_result,
                    translation: Some(combined_translation),
                    translation_error: None,
                    total_ms: started.elapsed().as_millis() as u64,
                });
            }
        }
        let ocr_result = ocr.recognize(image)?;
        let translate_req = TranslateRequest {
            text: ocr_result.text.clone(),
            target_lang: target_lang.to_string(),
        };
        match translator.translate(&translate_req) {
            Ok(value) => translation = Some(value),
            Err(err) => translation_error = Some(err.message()),
        }
        return Ok(OcrTranslateOutput {
            ocr: ocr_result,
            translation,
            translation_error,
            total_ms: started.elapsed().as_millis() as u64,
        });
    }

    let ocr_result = ocr.recognize(image)?;
    Ok(OcrTranslateOutput {
        ocr: ocr_result,
        translation: None,
        translation_error,
        total_ms: started.elapsed().as_millis() as u64,
    })
}

pub fn run_capture(
    capture: &dyn CaptureBackend,
    capture_request: CaptureRequest,
    annotate: Option<&dyn AnnotateBackend>,
) -> Result<CaptureOutput> {
    let mut output = capture.capture(&capture_request)?;
    if !output.annotated {
        if let Some(annotate) = annotate {
            output.path = annotate.annotate(&output.path)?;
            output.annotated = true;
        }
    }
    Ok(output)
}

pub fn run_pipeline(req: &PipelineRequest<'_>) -> Result<PipelineOutput> {
    let started = Instant::now();
    let capture = run_capture(req.capture, req.capture_request.clone(), req.annotate)?;

    let mut translation = None;
    let mut translation_error = None;

    if let Some(translator) = req.translate {
        if req.combined_translate {
            if let Some((ocr_result, combined_translation)) = req
                .ocr
                .recognize_with_translation(&capture.path, &req.target_lang)?
            {
                return Ok(PipelineOutput {
                    capture,
                    ocr: ocr_result,
                    translation: Some(combined_translation),
                    translation_error: None,
                    total_ms: started.elapsed().as_millis() as u64,
                });
            }
        }

        let ocr_result = req.ocr.recognize(&capture.path)?;
        let translate_req = TranslateRequest {
            text: ocr_result.text.clone(),
            target_lang: req.target_lang.clone(),
        };
        match translator.translate(&translate_req) {
            Ok(value) => translation = Some(value),
            Err(err) => translation_error = Some(err.message()),
        }
        return Ok(PipelineOutput {
            capture,
            ocr: ocr_result,
            translation,
            translation_error,
            total_ms: started.elapsed().as_millis() as u64,
        });
    }

    let ocr_result = req.ocr.recognize(&capture.path)?;
    Ok(PipelineOutput {
        capture,
        ocr: ocr_result,
        translation: None,
        translation_error,
        total_ms: started.elapsed().as_millis() as u64,
    })
}

pub fn empty_text_error() -> SnapreadError {
    SnapreadError::Backend("没有可翻译的文字".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Capabilities, OcrLine, PanelModel, PanelOutcome};
    use crate::traits::Panel;
    use std::path::{Path, PathBuf};
    use std::sync::{Arc, Mutex};

    #[derive(Clone)]
    struct StubCapture {
        calls: Arc<Mutex<Vec<CaptureRequest>>>,
        annotated: bool,
        result: std::result::Result<CaptureOutput, String>,
    }

    impl CaptureBackend for StubCapture {
        fn name(&self) -> &str {
            "stub-capture"
        }
        fn probe(&self) -> Capabilities {
            Capabilities {
                available: true,
                region: true,
                full: true,
                host_annotate: true,
                ..Default::default()
            }
        }
        fn capture(&self, req: &CaptureRequest) -> Result<CaptureOutput> {
            self.calls.lock().unwrap().push(req.clone());
            match &self.result {
                Ok(output) => Ok(CaptureOutput {
                    path: output.path.clone(),
                    annotated: self.annotated,
                }),
                Err(msg) => Err(SnapreadError::Canceled(msg.clone())),
            }
        }
    }

    struct StubAnnotate {
        calls: Arc<Mutex<Vec<PathBuf>>>,
        fail: bool,
    }

    impl AnnotateBackend for StubAnnotate {
        fn name(&self) -> &str {
            "stub-annotate"
        }
        fn annotate(&self, img: &Path) -> Result<PathBuf> {
            self.calls.lock().unwrap().push(img.to_path_buf());
            if self.fail {
                return Err(SnapreadError::Unavailable("builtin unavailable".into()));
            }
            Ok(img.with_file_name("annotated.png"))
        }
    }

    struct StubOcr {
        calls: Arc<Mutex<Vec<PathBuf>>>,
        text: String,
        combined: Option<(String, String)>,
    }

    impl OcrEngine for StubOcr {
        fn name(&self) -> &str {
            if self.combined.is_some() {
                "llm"
            } else {
                "rapidocr_py"
            }
        }
        fn recognize(&self, img: &Path) -> Result<OcrResult> {
            self.calls.lock().unwrap().push(img.to_path_buf());
            Ok(OcrResult {
                ok: true,
                engine: "rapidocr_py".into(),
                ms: 5,
                text: self.text.clone(),
                lines: vec![OcrLine {
                    text: self.text.clone(),
                    score: 0.9,
                }],
                error: None,
                detail: None,
            })
        }
        fn recognize_with_translation(
            &self,
            img: &Path,
            target_lang: &str,
        ) -> Result<Option<(OcrResult, Translation)>> {
            if let Some((original, translated)) = &self.combined {
                self.calls.lock().unwrap().push(img.to_path_buf());
                let ocr = OcrResult {
                    ok: true,
                    engine: "llm".into(),
                    ms: 7,
                    text: original.clone(),
                    lines: vec![OcrLine {
                        text: original.clone(),
                        score: 0.0,
                    }],
                    error: None,
                    detail: None,
                };
                let translation = Translation {
                    original: original.clone(),
                    translation: translated.clone(),
                    engine: "llm".into(),
                    target_lang: target_lang.to_string(),
                    error: None,
                };
                return Ok(Some((ocr, translation)));
            }
            Ok(None)
        }
    }

    struct StubTranslate {
        calls: Arc<Mutex<Vec<TranslateRequest>>>,
        fail: bool,
    }

    impl TranslateEngine for StubTranslate {
        fn name(&self) -> &str {
            "stub-translate"
        }
        fn translate(&self, req: &TranslateRequest) -> Result<Translation> {
            self.calls.lock().unwrap().push(req.clone());
            if self.fail {
                return Err(SnapreadError::Http("network down".into()));
            }
            Ok(Translation {
                original: req.text.clone(),
                translation: format!("[{}] {}", req.target_lang, req.text),
                engine: "stub".into(),
                target_lang: req.target_lang.clone(),
                error: None,
            })
        }
    }

    struct UnusedPanel;
    impl Panel for UnusedPanel {
        fn name(&self) -> &str {
            "none"
        }
        fn show(&self, _model: &PanelModel) -> Result<PanelOutcome> {
            Ok(PanelOutcome::Closed)
        }
    }

    fn capture_request() -> CaptureRequest {
        CaptureRequest {
            mode: crate::model::CaptureMode::Region,
            dir: PathBuf::from("/tmp/x"),
            filename: "a.png".into(),
            annotate: false,
        }
    }

    #[test]
    fn pipeline_runs_capture_annotate_ocr_translate() {
        let capture_calls = Arc::new(Mutex::new(Vec::new()));
        let annotate_calls = Arc::new(Mutex::new(Vec::new()));
        let ocr_calls = Arc::new(Mutex::new(Vec::new()));
        let translate_calls = Arc::new(Mutex::new(Vec::new()));

        let capture = StubCapture {
            calls: capture_calls.clone(),
            annotated: false,
            result: Ok(CaptureOutput {
                path: PathBuf::from("/tmp/x/a.png"),
                annotated: false,
            }),
        };
        let annotate = StubAnnotate {
            calls: annotate_calls.clone(),
            fail: false,
        };
        let ocr = StubOcr {
            calls: ocr_calls.clone(),
            text: "hello".into(),
            combined: None,
        };
        let translate = StubTranslate {
            calls: translate_calls.clone(),
            fail: false,
        };

        let output = run_pipeline(&PipelineRequest {
            capture: &capture,
            capture_request: capture_request(),
            annotate: Some(&annotate),
            ocr: &ocr,
            translate: Some(&translate),
            combined_translate: false,
            target_lang: "zh-CN".into(),
        })
        .unwrap();

        assert_eq!(capture_calls.lock().unwrap().len(), 1);
        assert_eq!(
            annotate_calls.lock().unwrap()[0],
            PathBuf::from("/tmp/x/a.png")
        );
        assert_eq!(
            ocr_calls.lock().unwrap()[0],
            PathBuf::from("/tmp/x/annotated.png")
        );
        assert_eq!(translate_calls.lock().unwrap()[0].text, "hello");
        assert!(output.capture.annotated);
        assert_eq!(output.translation.unwrap().translation, "[zh-CN] hello");
        assert!(output.translation_error.is_none());
        let _ = UnusedPanel;
    }

    #[test]
    fn pipeline_skips_annotate_when_capture_already_annotated() {
        let capture_calls = Arc::new(Mutex::new(Vec::new()));
        let annotate_calls = Arc::new(Mutex::new(Vec::new()));
        let ocr_calls = Arc::new(Mutex::new(Vec::new()));
        let capture = StubCapture {
            calls: capture_calls,
            annotated: true,
            result: Ok(CaptureOutput {
                path: PathBuf::from("/tmp/x/drawn.png"),
                annotated: true,
            }),
        };
        let annotate = StubAnnotate {
            calls: annotate_calls.clone(),
            fail: true,
        };
        let ocr = StubOcr {
            calls: ocr_calls.clone(),
            text: "drawn".into(),
            combined: None,
        };
        let output = run_pipeline(&PipelineRequest {
            capture: &capture,
            capture_request: capture_request(),
            annotate: Some(&annotate),
            ocr: &ocr,
            translate: None,
            combined_translate: false,
            target_lang: "zh-CN".into(),
        })
        .unwrap();
        assert!(annotate_calls.lock().unwrap().is_empty());
        assert_eq!(
            ocr_calls.lock().unwrap()[0],
            PathBuf::from("/tmp/x/drawn.png")
        );
        assert!(output.translation.is_none());
    }

    #[test]
    fn pipeline_combined_single_call() {
        let capture_calls = Arc::new(Mutex::new(Vec::new()));
        let ocr_calls = Arc::new(Mutex::new(Vec::new()));
        let translate_calls = Arc::new(Mutex::new(Vec::new()));
        let capture = StubCapture {
            calls: capture_calls,
            annotated: false,
            result: Ok(CaptureOutput {
                path: PathBuf::from("/tmp/x/a.png"),
                annotated: false,
            }),
        };
        let ocr = StubOcr {
            calls: ocr_calls.clone(),
            text: String::new(),
            combined: Some(("hello".into(), "你好".into())),
        };
        let translate = StubTranslate {
            calls: translate_calls.clone(),
            fail: false,
        };
        let output = run_pipeline(&PipelineRequest {
            capture: &capture,
            capture_request: capture_request(),
            annotate: None,
            ocr: &ocr,
            translate: Some(&translate),
            combined_translate: true,
            target_lang: "zh-CN".into(),
        })
        .unwrap();
        assert_eq!(ocr_calls.lock().unwrap().len(), 1);
        assert!(translate_calls.lock().unwrap().is_empty());
        assert_eq!(output.ocr.text, "hello");
        assert_eq!(output.translation.unwrap().translation, "你好");
    }

    #[test]
    fn pipeline_translation_failure_keeps_original() {
        let capture_calls = Arc::new(Mutex::new(Vec::new()));
        let ocr_calls = Arc::new(Mutex::new(Vec::new()));
        let translate_calls = Arc::new(Mutex::new(Vec::new()));
        let capture = StubCapture {
            calls: capture_calls,
            annotated: false,
            result: Ok(CaptureOutput {
                path: PathBuf::from("/tmp/x/a.png"),
                annotated: false,
            }),
        };
        let ocr = StubOcr {
            calls: ocr_calls,
            text: "hello".into(),
            combined: None,
        };
        let translate = StubTranslate {
            calls: translate_calls,
            fail: true,
        };
        let output = run_pipeline(&PipelineRequest {
            capture: &capture,
            capture_request: capture_request(),
            annotate: None,
            ocr: &ocr,
            translate: Some(&translate),
            combined_translate: false,
            target_lang: "zh-CN".into(),
        })
        .unwrap();
        assert_eq!(output.ocr.text, "hello");
        assert!(output.translation.is_none());
        assert!(output
            .translation_error
            .as_deref()
            .unwrap()
            .contains("network down"));
    }

    #[test]
    fn pipeline_cancel_maps_to_exit_code_2() {
        let capture = StubCapture {
            calls: Arc::new(Mutex::new(Vec::new())),
            annotated: false,
            result: Err("esc".into()),
        };
        let ocr = StubOcr {
            calls: Arc::new(Mutex::new(Vec::new())),
            text: String::new(),
            combined: None,
        };
        let err = run_pipeline(&PipelineRequest {
            capture: &capture,
            capture_request: capture_request(),
            annotate: None,
            ocr: &ocr,
            translate: None,
            combined_translate: false,
            target_lang: "zh-CN".into(),
        })
        .unwrap_err();
        assert_eq!(err.exit_code(), crate::ExitCode::Canceled);
        assert_eq!(empty_text_error().exit_code(), crate::ExitCode::Failure);
    }

    #[test]
    fn rerun_ocr_translate_uses_existing_image() {
        let ocr_calls = Arc::new(Mutex::new(Vec::new()));
        let translate_calls = Arc::new(Mutex::new(Vec::new()));
        let ocr = StubOcr {
            calls: ocr_calls.clone(),
            text: "hello".into(),
            combined: None,
        };
        let translate = StubTranslate {
            calls: translate_calls.clone(),
            fail: false,
        };
        let image = PathBuf::from("/tmp/x/saved.png");
        let output = run_ocr_translate(&image, &ocr, Some(&translate), false, "ja").unwrap();
        assert_eq!(ocr_calls.lock().unwrap()[0], image);
        assert_eq!(translate_calls.lock().unwrap()[0].target_lang, "ja");
        assert_eq!(output.ocr.text, "hello");
        assert_eq!(output.translation.unwrap().translation, "[ja] hello");
        assert!(output.translation_error.is_none());
    }

    #[test]
    fn rerun_ocr_translate_keeps_original_on_translate_error() {
        let ocr = StubOcr {
            calls: Arc::new(Mutex::new(Vec::new())),
            text: "hello".into(),
            combined: None,
        };
        let translate = StubTranslate {
            calls: Arc::new(Mutex::new(Vec::new())),
            fail: true,
        };
        let output = run_ocr_translate(
            Path::new("/tmp/x/saved.png"),
            &ocr,
            Some(&translate),
            false,
            "zh-CN",
        )
        .unwrap();
        assert_eq!(output.ocr.text, "hello");
        assert!(output.translation.is_none());
        assert!(output
            .translation_error
            .as_deref()
            .unwrap()
            .contains("network down"));
    }

    #[test]
    fn rerun_ocr_translate_supports_combined_call() {
        let ocr_calls = Arc::new(Mutex::new(Vec::new()));
        let translate_calls = Arc::new(Mutex::new(Vec::new()));
        let ocr = StubOcr {
            calls: ocr_calls.clone(),
            text: String::new(),
            combined: Some(("hello".into(), "你好".into())),
        };
        let translate = StubTranslate {
            calls: translate_calls.clone(),
            fail: false,
        };
        let output = run_ocr_translate(
            Path::new("/tmp/x/saved.png"),
            &ocr,
            Some(&translate),
            true,
            "zh-CN",
        )
        .unwrap();
        assert_eq!(ocr_calls.lock().unwrap().len(), 1);
        assert!(translate_calls.lock().unwrap().is_empty());
        assert_eq!(output.ocr.text, "hello");
        assert_eq!(output.translation.unwrap().translation, "你好");
    }
}
