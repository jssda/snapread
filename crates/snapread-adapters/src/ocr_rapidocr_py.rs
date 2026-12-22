use crate::runner::{program_exists, truncate_text, CommandRunner, RealRunner};
use serde::Deserialize;
use snapread_core::config::{expand_tilde, OcrConfig};
use snapread_core::model::{OcrLine, OcrResult};
use snapread_core::process::CommandSpec;
use snapread_core::traits::OcrEngine;
use snapread_core::{Result, SnapreadError};
use std::path::{Path, PathBuf};

#[derive(Debug, Deserialize)]
struct HelperResponse {
    ok: bool,
    #[serde(default)]
    engine: Option<String>,
    #[serde(default)]
    ms: Option<u64>,
    #[serde(default)]
    lines: Option<Vec<OcrLine>>,
    #[serde(default)]
    text: Option<String>,
    #[serde(default)]
    error: Option<String>,
    #[serde(default)]
    detail: Option<String>,
}

pub struct RapidOcrEngine {
    python: PathBuf,
    helper: PathBuf,
    lang: String,
    timeout_ms: u64,
    runner: Box<dyn CommandRunner>,
}

impl RapidOcrEngine {
    pub fn new(config: &OcrConfig) -> Self {
        Self {
            python: expand_tilde(&config.rapidocr_python),
            helper: expand_tilde(&config.rapidocr_helper),
            lang: config.lang.clone(),
            timeout_ms: config.timeout_ms,
            runner: Box::new(RealRunner),
        }
    }

    pub fn with_runner(mut self, runner: Box<dyn CommandRunner>) -> Self {
        self.runner = runner;
        self
    }

    pub fn python_path(&self) -> &Path {
        &self.python
    }

    pub fn helper_path(&self) -> &Path {
        &self.helper
    }

    pub fn python_available(&self) -> bool {
        self.python.is_file()
            || (self.python.components().count() == 1
                && program_exists(&self.python.to_string_lossy()).is_some())
    }

    pub fn is_available(&self) -> bool {
        self.python_available() && self.helper.is_file()
    }

    pub fn build_args(&self, image: &Path) -> Vec<String> {
        let helper = self.helper.to_string_lossy().to_string();
        if self.lang.trim().is_empty() || self.lang.trim() == "ch" {
            vec![helper, "--json".into(), image.to_string_lossy().to_string()]
        } else {
            vec![
                helper,
                "--lang".into(),
                self.lang.trim().to_string(),
                "--json".into(),
                image.to_string_lossy().to_string(),
            ]
        }
    }
}

fn parse_json_value(stdout: &str) -> Result<serde_json::Value> {
    let trimmed = stdout.trim();
    if let Ok(value) = serde_json::from_str::<serde_json::Value>(trimmed) {
        return Ok(value);
    }
    if let (Some(start), Some(end)) = (trimmed.find('{'), trimmed.rfind('}')) {
        if start < end {
            if let Ok(value) = serde_json::from_str::<serde_json::Value>(&trimmed[start..=end]) {
                return Ok(value);
            }
        }
    }
    Err(SnapreadError::Parse(format!(
        "OCR helper 输出不是合法 JSON: {}",
        truncate_text(trimmed, 200)
    )))
}

pub fn parse_helper_json(stdout: &str) -> Result<OcrResult> {
    let value = parse_json_value(stdout)?;
    let response: HelperResponse = serde_json::from_value(value)
        .map_err(|err| SnapreadError::Parse(format!("OCR helper JSON 字段不合法: {err}")))?;
    if !response.ok {
        let code = response.error.unwrap_or_else(|| "OCR_FAILED".into());
        let detail = response.detail.unwrap_or_default();
        let message = if detail.trim().is_empty() {
            code
        } else {
            format!("{code}: {}", truncate_text(&detail, 500))
        };
        return Err(SnapreadError::Backend(message));
    }
    let lines = response.lines.unwrap_or_default();
    let text = response.text.unwrap_or_else(|| {
        lines
            .iter()
            .map(|line| line.text.as_str())
            .collect::<Vec<_>>()
            .join("\n")
    });
    Ok(OcrResult {
        ok: true,
        engine: response.engine.unwrap_or_else(|| "rapidocr".into()),
        ms: response.ms.unwrap_or(0),
        text,
        lines,
        error: None,
        detail: None,
    })
}

impl OcrEngine for RapidOcrEngine {
    fn name(&self) -> &str {
        "rapidocr_py"
    }

    fn recognize(&self, img: &Path) -> Result<OcrResult> {
        if !img.is_file() {
            return Err(SnapreadError::Config(format!(
                "图片不存在: {}",
                img.display()
            )));
        }
        if !self.python_available() {
            return Err(SnapreadError::Unavailable(format!(
                "RapidOCR Python 不存在: {}（请按 docs/plan.md 创建 venv）",
                self.python.display()
            )));
        }
        if !self.helper.is_file() {
            return Err(SnapreadError::Unavailable(format!(
                "OCR helper 不存在: {}（仓库内提供 python/ocr_helper.py）",
                self.helper.display()
            )));
        }
        let args = self.build_args(img);
        let program = self.python.to_string_lossy().to_string();
        let spec = CommandSpec::new(program, args, self.timeout_ms)
            .env_remove("PYTHONPATH")
            .env_remove("PYTHONHOME")
            .env_remove("PYTHONSTARTUP")
            .env_set("PYTHONNOUSERSITE", "1");
        let output = self.runner.run(&spec)?;
        if output.timed_out {
            return Err(SnapreadError::Timeout(format!(
                "OCR 超时（{} ms）",
                self.timeout_ms
            )));
        }
        if !output.success() {
            if let Ok(parsed) = parse_helper_json(&output.stdout) {
                return Ok(parsed);
            }
            let detail = if !output.stderr.trim().is_empty() {
                &output.stderr
            } else {
                &output.stdout
            };
            return Err(SnapreadError::Backend(format!(
                "OCR 子进程失败（退出码 {:?}）: {}",
                output.status_code,
                truncate_text(detail, 500)
            )));
        }
        parse_helper_json(&output.stdout).map_err(|err| {
            SnapreadError::Parse(format!(
                "{err}; stderr: {}",
                truncate_text(&output.stderr, 300)
            ))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use snapread_core::process::ProcessOutput;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    fn test_dir(tag: &str) -> PathBuf {
        static COUNTER: AtomicUsize = AtomicUsize::new(0);
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/test-tmp")
            .join(format!("{tag}-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    struct StubRunner {
        calls: Arc<Mutex<Vec<CommandSpec>>>,
        status: Option<i32>,
        timed_out: bool,
        stdout: String,
        stderr: String,
    }

    impl CommandRunner for StubRunner {
        fn run(&self, spec: &CommandSpec) -> Result<ProcessOutput> {
            self.calls.lock().unwrap().push(spec.clone());
            Ok(ProcessOutput {
                status_code: self.status,
                stdout: self.stdout.clone(),
                stderr: self.stderr.clone(),
                timed_out: self.timed_out,
            })
        }
    }

    fn make_engine(dir: &Path, runner: Box<dyn CommandRunner>) -> RapidOcrEngine {
        let python = dir.join("python");
        let helper = dir.join("ocr_helper.py");
        std::fs::write(&python, b"#!/bin/sh\n").unwrap();
        std::fs::write(&helper, b"# helper\n").unwrap();
        RapidOcrEngine {
            python,
            helper,
            lang: "ch".into(),
            timeout_ms: 1000,
            runner,
        }
    }

    #[test]
    fn parse_helper_success_json() {
        let stdout = r#"{"ok":true,"engine":"rapidocr","ms":812,"lines":[{"text":"第一行","score":0.98},{"text":"第二行","score":0.9}],"text":"第一行\n第二行"}"#;
        let result = parse_helper_json(stdout).unwrap();
        assert!(result.ok);
        assert_eq!(result.engine, "rapidocr");
        assert_eq!(result.ms, 812);
        assert_eq!(result.text, "第一行\n第二行");
        assert_eq!(result.lines.len(), 2);
        assert_eq!(result.lines[0].text, "第一行");
        assert_eq!(result.lines[0].score, 0.98);
    }

    #[test]
    fn parse_helper_failure_json() {
        let stdout = r#"{"ok":false,"error":"MODEL_LOAD_FAILED","detail":"boom"}"#;
        let err = parse_helper_json(stdout).unwrap_err();
        let text = err.to_string();
        assert!(text.contains("MODEL_LOAD_FAILED"));
        assert!(text.contains("boom"));
    }

    #[test]
    fn parse_helper_malformed_json() {
        assert!(matches!(
            parse_helper_json("not json"),
            Err(SnapreadError::Parse(_))
        ));
        assert!(parse_helper_json("{}").is_err());
    }

    #[test]
    fn build_args_default_and_lang() {
        let dir = test_dir("rapid-args");
        let engine = RapidOcrEngine {
            python: dir.join("python"),
            helper: dir.join("ocr_helper.py"),
            lang: "ch".into(),
            timeout_ms: 1000,
            runner: Box::new(StubRunner {
                calls: Arc::new(Mutex::new(Vec::new())),
                status: Some(0),
                timed_out: false,
                stdout: String::new(),
                stderr: String::new(),
            }),
        };
        let image = dir.join("img.png");
        assert_eq!(
            engine.build_args(&image),
            vec![
                dir.join("ocr_helper.py").to_string_lossy().to_string(),
                "--json".into(),
                image.to_string_lossy().to_string()
            ]
        );
        let engine_en = RapidOcrEngine {
            python: dir.join("python"),
            helper: dir.join("ocr_helper.py"),
            lang: "en".into(),
            timeout_ms: 1000,
            runner: Box::new(StubRunner {
                calls: Arc::new(Mutex::new(Vec::new())),
                status: Some(0),
                timed_out: false,
                stdout: String::new(),
                stderr: String::new(),
            }),
        };
        assert_eq!(
            engine_en.build_args(&image),
            vec![
                dir.join("ocr_helper.py").to_string_lossy().to_string(),
                "--lang".into(),
                "en".into(),
                "--json".into(),
                image.to_string_lossy().to_string()
            ]
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn recognize_success_with_stub_runner() {
        let dir = test_dir("rapid-ok");
        let image = dir.join("img.png");
        std::fs::write(&image, b"png").unwrap();
        let calls = Arc::new(Mutex::new(Vec::new()));
        let engine = make_engine(
            &dir,
            Box::new(StubRunner {
                calls: calls.clone(),
                status: Some(0),
                timed_out: false,
                stdout: r#"{"ok":true,"engine":"rapidocr","ms":10,"lines":[{"text":"hello","score":0.99}],"text":"hello"}"#.into(),
                stderr: String::new(),
            }),
        );
        let result = engine.recognize(&image).unwrap();
        assert_eq!(result.text, "hello");
        let recorded = calls.lock().unwrap();
        assert_eq!(recorded.len(), 1);
        assert!(recorded[0].env_remove.iter().any(|k| k == "PYTHONPATH"));
        assert!(recorded[0]
            .env_set
            .iter()
            .any(|(k, v)| k == "PYTHONNOUSERSITE" && v == "1"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn recognize_missing_env_is_unavailable() {
        let dir = test_dir("rapid-missing");
        let image = dir.join("img.png");
        std::fs::write(&image, b"png").unwrap();
        let engine = RapidOcrEngine {
            python: dir.join("no-python"),
            helper: dir.join("no-helper.py"),
            lang: "ch".into(),
            timeout_ms: 1000,
            runner: Box::new(StubRunner {
                calls: Arc::new(Mutex::new(Vec::new())),
                status: Some(0),
                timed_out: false,
                stdout: String::new(),
                stderr: String::new(),
            }),
        };
        let err = engine.recognize(&image).unwrap_err();
        assert!(matches!(err, SnapreadError::Unavailable(_)));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn recognize_timeout_and_failure() {
        let dir = test_dir("rapid-fail");
        let image = dir.join("img.png");
        std::fs::write(&image, b"png").unwrap();

        let timeout_engine = make_engine(
            &dir,
            Box::new(StubRunner {
                calls: Arc::new(Mutex::new(Vec::new())),
                status: None,
                timed_out: true,
                stdout: String::new(),
                stderr: String::new(),
            }),
        );
        assert!(matches!(
            timeout_engine.recognize(&image),
            Err(SnapreadError::Timeout(_))
        ));

        let fail_engine = make_engine(
            &dir,
            Box::new(StubRunner {
                calls: Arc::new(Mutex::new(Vec::new())),
                status: Some(1),
                timed_out: false,
                stdout: r#"{"ok":false,"error":"OCR_FAILED","detail":"bad image"}"#.into(),
                stderr: String::new(),
            }),
        );
        let err = fail_engine.recognize(&image).unwrap_err();
        assert!(matches!(err, SnapreadError::Backend(_)));
        assert!(err.to_string().contains("OCR_FAILED"));
        let _ = std::fs::remove_dir_all(dir);
    }
}
