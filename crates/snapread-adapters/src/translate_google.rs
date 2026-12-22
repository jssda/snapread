use crate::http::{build_agent, http_get};
use serde_json::Value;
use snapread_core::config::{is_supported_target_lang, GoogleConfig, TARGET_LANGS};
use snapread_core::model::{TranslateRequest, Translation};
use snapread_core::traits::TranslateEngine;
use snapread_core::{Result, SnapreadError};

pub const GOOGLE_ENDPOINT_BASE: &str = "https://translate.googleapis.com/translate_a/single";

pub struct GoogleTranslate {
    config: GoogleConfig,
    endpoint_base: String,
}

impl GoogleTranslate {
    pub fn new(config: GoogleConfig) -> Self {
        Self {
            config,
            endpoint_base: GOOGLE_ENDPOINT_BASE.to_string(),
        }
    }

    pub fn with_endpoint_base(mut self, endpoint_base: impl Into<String>) -> Self {
        self.endpoint_base = endpoint_base.into();
        self
    }
}

fn percent_encode(input: &str) -> String {
    let mut out = String::new();
    for byte in input.as_bytes() {
        let ch = *byte as char;
        if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.' | '~') {
            out.push(ch);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

pub fn build_url(endpoint_base: &str, text: &str, target_lang: &str) -> String {
    format!(
        "{endpoint_base}?client=gtx&sl=auto&tl={}&dt=t&q={}",
        percent_encode(target_lang),
        percent_encode(text)
    )
}

pub fn parse_google_response(body: &str) -> Result<String> {
    let value: Value = serde_json::from_str(body)
        .map_err(|err| SnapreadError::Parse(format!("Google 翻译响应不是合法 JSON: {err}")))?;
    let segments = value
        .get(0)
        .and_then(|item| item.as_array())
        .ok_or_else(|| SnapreadError::Parse("Google 翻译响应缺少 [0] 数组".into()))?;
    let mut out = String::new();
    for segment in segments {
        if let Some(array) = segment.as_array() {
            if let Some(text) = array.first().and_then(|item| item.as_str()) {
                out.push_str(text);
            }
        }
    }
    if out.trim().is_empty() {
        return Err(SnapreadError::Backend("Google 翻译返回空结果".into()));
    }
    Ok(out)
}

impl TranslateEngine for GoogleTranslate {
    fn name(&self) -> &str {
        "google"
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
        let url = build_url(&self.endpoint_base, &req.text, &req.target_lang);
        let agent = build_agent(
            self.config.proxy_mode,
            &self.config.proxy,
            self.config.timeout_ms,
        )?;
        let body = http_get(&agent, &url)?;
        let translation = parse_google_response(&body)?;
        Ok(Translation {
            original: req.text.clone(),
            translation,
            engine: "google".into(),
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

    #[test]
    fn parse_google_sample() {
        let body = r#"[[["你好","hello",null,null,10],["世界","world",null,null,10]],null,"en",null,null,null,1,null,null,null,null,null,null,[]]"#;
        assert_eq!(parse_google_response(body).unwrap(), "你好世界");
    }

    #[test]
    fn parse_google_invalid() {
        assert!(parse_google_response("not json").is_err());
        assert!(parse_google_response("{}").is_err());
        assert!(parse_google_response("[[],null,\"en\"]").is_err());
    }

    #[test]
    fn build_url_encodes_text() {
        let url = build_url(GOOGLE_ENDPOINT_BASE, "hello world & 你好", "zh-CN");
        assert!(url.starts_with("https://translate.googleapis.com/translate_a/single?client=gtx&sl=auto&tl=zh-CN&dt=t&q="));
        assert!(url.contains("hello%20world%20%26%20%E4%BD%A0%E5%A5%BD"));
    }

    #[test]
    fn rejects_unsupported_language_and_empty_text() {
        let engine = GoogleTranslate::new(GoogleConfig::default());
        assert!(engine
            .translate(&TranslateRequest {
                text: "hello".into(),
                target_lang: "xx".into()
            })
            .is_err());
        assert!(engine
            .translate(&TranslateRequest {
                text: "  ".into(),
                target_lang: "zh-CN".into()
            })
            .is_err());
    }

    #[test]
    fn translate_against_mock_server_direct() {
        let server = MockServer::start("200 OK", r#"[[["你好","hello",null,null,10]],null,"en"]"#);
        let engine = GoogleTranslate::new(GoogleConfig {
            proxy_mode: ProxyMode::Direct,
            proxy: String::new(),
            timeout_ms: 5000,
        })
        .with_endpoint_base(format!("{}/translate_a/single", server.base_url));
        let result = engine
            .translate(&TranslateRequest {
                text: "hello".into(),
                target_lang: "zh-CN".into(),
            })
            .unwrap();
        assert_eq!(result.original, "hello");
        assert_eq!(result.translation, "你好");
        assert_eq!(result.engine, "google");
        assert_eq!(result.target_lang, "zh-CN");
        let captured = server.request();
        assert!(captured
            .request_line
            .starts_with("GET /translate_a/single?"));
        assert!(captured.request_line.contains("client=gtx"));
        assert!(captured.request_line.contains("sl=auto"));
        assert!(captured.request_line.contains("tl=zh-CN"));
        assert!(captured.request_line.contains("dt=t"));
        assert!(captured.request_line.contains("q=hello"));
    }

    #[test]
    fn translate_against_mock_server_via_custom_proxy() {
        let server = MockServer::start("200 OK", r#"[[["你好","hello",null,null,10]],null,"en"]"#);
        let engine = GoogleTranslate::new(GoogleConfig {
            proxy_mode: ProxyMode::Custom,
            proxy: server.base_url.clone(),
            timeout_ms: 5000,
        })
        .with_endpoint_base("http://translate.invalid/translate_a/single");
        let result = engine
            .translate(&TranslateRequest {
                text: "hello".into(),
                target_lang: "zh-CN".into(),
            })
            .unwrap();
        assert_eq!(result.translation, "你好");
        let captured = server.request();
        assert!(captured
            .request_line
            .contains("translate.invalid/translate_a/single"));
    }
}
