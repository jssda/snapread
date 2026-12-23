use crate::http::{chat_completion, require_api_key, validate_chat_config};
use serde_json::{json, Value};
use snapread_core::config::{is_supported_target_lang, LlmConfig, TARGET_LANGS};
use snapread_core::model::{TranslateRequest, Translation};
use snapread_core::traits::TranslateEngine;
use snapread_core::{Result, SnapreadError};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CombinedTranslation {
    pub original: String,
    pub translation: String,
}

pub fn combined_prompt(target_lang: &str) -> String {
    format!(
        "识别图片中的文字，并翻译成 {target_lang}。\n只输出一个 JSON 对象，不要代码块、不要额外文字，格式：\n{{\"original\": \"原文（保留换行）\", \"translation\": \"译文\"}}"
    )
}

fn strip_code_fences(input: &str) -> &str {
    let trimmed = input.trim();
    let Some(rest) = trimmed.strip_prefix("```") else {
        return trimmed;
    };
    let body = match rest.split_once('\n') {
        Some((_, after_first_line)) => after_first_line,
        None => rest,
    };
    let body = body.trim_end();
    body.strip_suffix("```")
        .map(str::trim)
        .unwrap_or(body.trim())
}

pub fn parse_combined_response(content: &str) -> Result<CombinedTranslation> {
    let cleaned = strip_code_fences(content);
    let value: Value = match serde_json::from_str(cleaned) {
        Ok(value) => value,
        Err(_) => {
            let start = cleaned.find('{');
            let end = cleaned.rfind('}');
            match (start, end) {
                (Some(start), Some(end)) if start < end => {
                    serde_json::from_str(&cleaned[start..=end]).map_err(|err| {
                        SnapreadError::Parse(format!("LLM 一体化响应不是合法 JSON: {err}"))
                    })?
                }
                _ => return Err(SnapreadError::Parse("LLM 一体化响应不是合法 JSON".into())),
            }
        }
    };
    let original = value
        .get("original")
        .and_then(|item| item.as_str())
        .or_else(|| value.get("text").and_then(|item| item.as_str()))
        .map(str::trim)
        .unwrap_or("");
    let translation = value
        .get("translation")
        .and_then(|item| item.as_str())
        .map(str::trim)
        .unwrap_or("");
    if original.is_empty() {
        return Err(SnapreadError::Backend("LLM 一体化响应缺少 original".into()));
    }
    if translation.is_empty() {
        return Err(SnapreadError::Backend(
            "LLM 一体化响应缺少 translation".into(),
        ));
    }
    Ok(CombinedTranslation {
        original: original.to_string(),
        translation: translation.to_string(),
    })
}

pub struct LlmTranslate {
    config: LlmConfig,
    api_key_override: Option<String>,
}

impl LlmTranslate {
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

    pub fn build_body(&self, text: &str, target_lang: &str) -> Value {
        let mut body = json!({
            "model": self.config.model,
            "temperature": 0,
            "max_tokens": self.config.max_tokens,
            "messages": [
                {
                    "role": "system",
                    "content": format!(
                        "把下面的文字翻译成 {target_lang}，只输出译文，不要解释、不要加引号、不要 Markdown 代码块。"
                    )
                },
                {"role": "user", "content": text}
            ]
        });
        if self.config.disable_thinking {
            body["thinking"] = json!({"type": "disabled"});
        }
        body
    }
}

impl TranslateEngine for LlmTranslate {
    fn name(&self) -> &str {
        "llm"
    }

    fn translate(&self, req: &TranslateRequest) -> Result<Translation> {
        if !is_supported_target_lang(&req.target_lang) {
            return Err(SnapreadError::Config(format!(
                "不支持的目标语言 {}，可选: {}",
                req.target_lang,
                TARGET_LANGS.join(", ")
            )));
        }
        if req.text.trim().is_empty() {
            return Err(SnapreadError::Backend("没有可翻译的文字".into()));
        }
        validate_chat_config(&self.config)?;
        let api_key = require_api_key(&self.config, self.api_key_override.as_deref())?;
        let body = self.build_body(&req.text, &req.target_lang);
        let content = chat_completion(&self.config, &api_key, &body)?;
        let translation = content.trim().to_string();
        if translation.is_empty() {
            return Err(SnapreadError::Backend("LLM 翻译返回空文本".into()));
        }
        Ok(Translation {
            original: req.text.clone(),
            translation,
            engine: "llm".into(),
            target_lang: req.target_lang.clone(),
            error: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::MockServer;
    use snapread_core::config::ProxyMode;

    fn test_config(base_url: String) -> LlmConfig {
        LlmConfig {
            base_url,
            endpoint: "/chat/completions".into(),
            model: "text-model".into(),
            api_key_env: "SNAPREAD_TEST_TRANSLATE_KEY".into(),
            proxy_mode: ProxyMode::Direct,
            proxy: String::new(),
            timeout_ms: 5000,
            max_tokens: 4096,
            disable_thinking: false,
        }
    }

    #[test]
    fn combined_prompt_mentions_target_and_fields() {
        let prompt = combined_prompt("zh-CN");
        assert!(prompt.contains("zh-CN"));
        assert!(prompt.contains("original"));
        assert!(prompt.contains("translation"));
    }

    #[test]
    fn parse_combined_plain_fenced_and_wrapped() {
        let plain =
            parse_combined_response(r#"{"original":"hello","translation":"你好"}"#).unwrap();
        assert_eq!(plain.original, "hello");
        assert_eq!(plain.translation, "你好");

        let fenced =
            parse_combined_response("```json\n{\"original\":\"a\",\"translation\":\"b\"}\n```")
                .unwrap();
        assert_eq!(fenced.original, "a");
        assert_eq!(fenced.translation, "b");

        let wrapped =
            parse_combined_response("结果如下：{\"original\":\"x\",\"translation\":\"y\"} 完成")
                .unwrap();
        assert_eq!(wrapped.original, "x");
        assert_eq!(wrapped.translation, "y");

        assert!(parse_combined_response("not json").is_err());
        assert!(parse_combined_response(r#"{"original":"","translation":"b"}"#).is_err());
        assert!(parse_combined_response(r#"{"original":"a","translation":""}"#).is_err());
    }

    #[test]
    fn translate_llm_errors_without_key_or_model() {
        let cfg = LlmConfig {
            base_url: "http://127.0.0.1:1".into(),
            endpoint: "/chat/completions".into(),
            model: "m".into(),
            api_key_env: "SNAPREAD_TEST_MISSING_TRANSLATE_KEY".into(),
            proxy_mode: ProxyMode::Direct,
            proxy: String::new(),
            timeout_ms: 1000,
            ..Default::default()
        };
        let engine = LlmTranslate::new(cfg);
        let err = engine
            .translate(&TranslateRequest {
                text: "hello".into(),
                target_lang: "zh-CN".into(),
            })
            .unwrap_err();
        assert!(err
            .to_string()
            .contains("SNAPREAD_TEST_MISSING_TRANSLATE_KEY"));

        let no_model = LlmTranslate::new(LlmConfig {
            model: String::new(),
            ..test_config("http://127.0.0.1:1".into())
        })
        .with_api_key("k");
        let err = no_model
            .translate(&TranslateRequest {
                text: "hello".into(),
                target_lang: "zh-CN".into(),
            })
            .unwrap_err();
        assert!(err.to_string().contains("model"));
    }

    #[test]
    fn translate_llm_against_mock_server() {
        let response = json!({
            "choices": [{
                "message": {"content": "你好"},
                "finish_reason": "stop"
            }]
        })
        .to_string();
        let server = MockServer::start("200 OK", &response);
        let engine =
            LlmTranslate::new(test_config(server.base_url.clone())).with_api_key("secret-key");
        let result = engine
            .translate(&TranslateRequest {
                text: "hello".into(),
                target_lang: "zh-CN".into(),
            })
            .unwrap();
        assert_eq!(result.original, "hello");
        assert_eq!(result.translation, "你好");
        assert_eq!(result.engine, "llm");
        assert_eq!(result.target_lang, "zh-CN");
        let captured = server.request();
        assert!(captured
            .request_line
            .starts_with("POST /chat/completions HTTP/1.1"));
        assert!(captured
            .headers
            .to_ascii_lowercase()
            .contains("authorization: bearer secret-key"));
        assert!(captured.body.contains("text-model"));
        assert!(captured.body.contains("hello"));
        assert!(captured.body.contains("zh-CN"));
    }
}
