use crate::http::{chat_completion, encode_image_data_url, require_api_key, validate_chat_config};
use crate::translate_llm::{combined_prompt, parse_combined_response};
use serde_json::{json, Value};
use snapread_core::config::LlmConfig;
use snapread_core::model::{OcrLine, OcrResult, Translation};
use snapread_core::traits::OcrEngine;
use snapread_core::{Result, SnapreadError};
use std::path::Path;
use std::time::Instant;

pub const OCR_PROMPT: &str =
    "只识别图片中的文字，按原始阅读顺序逐行输出，保留换行与标点，不要解释、不要加引号、不要 Markdown 代码块。";

pub struct LlmOcrEngine {
    config: LlmConfig,
    api_key_override: Option<String>,
}

impl LlmOcrEngine {
    pub fn new(config: LlmConfig) -> Self {
        Self {
            config,
            api_key_override: None,
        }
    }

    pub fn with_api_key(mut self, key: impl Into<String>) -> Self {
        self.api_key_override = Some(key.into());
        self
    }

    pub fn build_body(&self, image_data_url: &str, prompt: &str) -> Value {
        let mut body = json!({
            "model": self.config.model,
            "temperature": 0,
            "max_tokens": self.config.max_tokens,
            "messages": [
                {
                    "role": "user",
                    "content": [
                        {"type": "text", "text": prompt},
                        {"type": "image_url", "image_url": {"url": image_data_url}}
                    ]
                }
            ]
        });
        if self.config.disable_thinking {
            body["thinking"] = json!({"type": "disabled"});
        }
        body
    }

    fn prepare(&self) -> Result<(String, String)> {
        validate_chat_config(&self.config)?;
        let api_key = require_api_key(&self.config, self.api_key_override.as_deref())?;
        Ok((self.config.model.clone(), api_key))
    }

    fn result_from_text(&self, text: String, ms: u64) -> OcrResult {
        let lines = text
            .lines()
            .filter(|line| !line.is_empty())
            .map(|line| OcrLine {
                text: line.to_string(),
                score: 0.0,
            })
            .collect();
        OcrResult {
            ok: true,
            engine: "llm".into(),
            ms,
            text,
            lines,
            error: None,
            detail: None,
        }
    }
}

impl OcrEngine for LlmOcrEngine {
    fn name(&self) -> &str {
        "llm"
    }

    fn recognize(&self, img: &Path) -> Result<OcrResult> {
        let started = Instant::now();
        let (_, api_key) = self.prepare()?;
        let data_url = encode_image_data_url(img)?;
        let body = self.build_body(&data_url, OCR_PROMPT);
        let content = chat_completion(&self.config, &api_key, &body)?;
        let text = content.trim().to_string();
        if text.is_empty() {
            return Err(SnapreadError::Backend("LLM OCR 返回空文本".into()));
        }
        Ok(self.result_from_text(text, started.elapsed().as_millis() as u64))
    }

    fn recognize_with_translation(
        &self,
        img: &Path,
        target_lang: &str,
    ) -> Result<Option<(OcrResult, Translation)>> {
        let started = Instant::now();
        let (_, api_key) = self.prepare()?;
        let data_url = encode_image_data_url(img)?;
        let prompt = combined_prompt(target_lang);
        let body = self.build_body(&data_url, &prompt);
        let content = chat_completion(&self.config, &api_key, &body)?;
        let combined = parse_combined_response(&content)?;
        let ms = started.elapsed().as_millis() as u64;
        let ocr = self.result_from_text(combined.original.clone(), ms);
        let translation = Translation {
            original: combined.original,
            translation: combined.translation,
            engine: "llm".into(),
            target_lang: target_lang.to_string(),
            error: None,
        };
        Ok(Some((ocr, translation)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::MockServer;
    use snapread_core::config::ProxyMode;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};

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

    fn config(base_url: String) -> LlmConfig {
        LlmConfig {
            base_url,
            endpoint: "/chat/completions".into(),
            model: "vision-model".into(),
            api_key_env: "SNAPREAD_TEST_LLM_KEY".into(),
            proxy_mode: ProxyMode::Direct,
            proxy: String::new(),
            timeout_ms: 5000,
            max_tokens: 4096,
            disable_thinking: false,
        }
    }

    #[test]
    fn build_body_contains_image_and_prompt() {
        let engine = LlmOcrEngine::new(config("http://127.0.0.1:1".into()));
        let body = engine.build_body("data:image/png;base64,AAAA", OCR_PROMPT);
        assert_eq!(body["model"], "vision-model");
        assert_eq!(
            body["messages"][0]["content"][1]["image_url"]["url"],
            "data:image/png;base64,AAAA"
        );
        assert_eq!(body["messages"][0]["content"][0]["text"], OCR_PROMPT);
    }

    #[test]
    fn missing_api_key_and_model_errors() {
        let dir = test_dir("llm-ocr-errors");
        let image = dir.join("img.png");
        std::fs::write(&image, b"png").unwrap();

        let missing_key = LlmOcrEngine::new(LlmConfig {
            base_url: "http://127.0.0.1:1".into(),
            endpoint: "/chat/completions".into(),
            model: "m".into(),
            api_key_env: "SNAPREAD_TEST_MISSING_KEY_XYZ".into(),
            proxy_mode: ProxyMode::Direct,
            proxy: String::new(),
            timeout_ms: 1000,
            ..Default::default()
        });
        let err = missing_key.recognize(&image).unwrap_err();
        assert!(err.to_string().contains("SNAPREAD_TEST_MISSING_KEY_XYZ"));

        let missing_model = LlmOcrEngine::new(LlmConfig {
            base_url: "http://127.0.0.1:1".into(),
            endpoint: "/chat/completions".into(),
            model: String::new(),
            api_key_env: "SNAPREAD_TEST_MISSING_KEY_XYZ".into(),
            proxy_mode: ProxyMode::Direct,
            proxy: String::new(),
            timeout_ms: 1000,
            ..Default::default()
        })
        .with_api_key("test-key");
        let err = missing_model.recognize(&image).unwrap_err();
        assert!(err.to_string().contains("model"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn recognize_against_mock_server() {
        let dir = test_dir("llm-ocr-mock");
        let image = dir.join("img.png");
        std::fs::write(&image, b"fake-png-bytes").unwrap();
        let response = json!({
            "choices": [{
                "message": {"content": "第一行\n第二行"},
                "finish_reason": "stop"
            }]
        })
        .to_string();
        let server = MockServer::start("200 OK", &response);
        let engine = LlmOcrEngine::new(config(server.base_url.clone())).with_api_key("secret-key");
        let result = engine.recognize(&image).unwrap();
        assert_eq!(result.engine, "llm");
        assert_eq!(result.text, "第一行\n第二行");
        assert_eq!(result.lines.len(), 2);
        assert_eq!(result.lines[0].text, "第一行");

        let captured = server.request();
        assert!(captured
            .request_line
            .starts_with("POST /chat/completions HTTP/1.1"));
        assert!(captured
            .headers
            .to_ascii_lowercase()
            .contains("authorization: bearer secret-key"));
        assert!(captured.body.contains("vision-model"));
        assert!(captured.body.contains("data:image/png;base64,"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn recognize_with_translation_single_request() {
        let dir = test_dir("llm-ocr-combined");
        let image = dir.join("img.png");
        std::fs::write(&image, b"fake-png-bytes").unwrap();
        let combined = r#"```json
{"original": "hello world", "translation": "你好世界"}
```"#;
        let response = json!({
            "choices": [{
                "message": {"content": combined},
                "finish_reason": "stop"
            }]
        })
        .to_string();
        let server = MockServer::start("200 OK", &response);
        let engine = LlmOcrEngine::new(config(server.base_url.clone())).with_api_key("secret-key");
        let (ocr, translation) = engine
            .recognize_with_translation(&image, "zh-CN")
            .unwrap()
            .unwrap();
        assert_eq!(ocr.text, "hello world");
        assert_eq!(translation.original, "hello world");
        assert_eq!(translation.translation, "你好世界");
        assert_eq!(translation.target_lang, "zh-CN");
        assert_eq!(translation.engine, "llm");
        let captured = server.request();
        assert!(captured.body.contains("zh-CN"));
        assert!(captured.body.contains("original"));
        let _ = std::fs::remove_dir_all(dir);
    }
}
