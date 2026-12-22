use crate::runner::truncate_text;
use base64::Engine as _;
use serde_json::Value;
use snapread_core::config::{LlmConfig, ProxyMode};
use snapread_core::{Result, SnapreadError};
use std::time::Duration;

pub fn build_agent(proxy_mode: ProxyMode, proxy: &str, timeout_ms: u64) -> Result<ureq::Agent> {
    let timeout = Duration::from_millis(timeout_ms.max(1));
    let mut builder = ureq::AgentBuilder::new()
        .timeout(timeout)
        .timeout_connect(timeout.min(Duration::from_secs(10)));
    match proxy_mode {
        ProxyMode::System => {
            builder = builder.try_proxy_from_env(true);
        }
        ProxyMode::Direct => {
            builder = builder.try_proxy_from_env(false);
        }
        ProxyMode::Custom => {
            let proxy = proxy.trim();
            if proxy.is_empty() {
                return Err(SnapreadError::Config(
                    "proxy_mode=custom 时必须配置 proxy".into(),
                ));
            }
            let parsed = ureq::Proxy::new(proxy)
                .map_err(|err| SnapreadError::Config(format!("无效代理地址 {proxy}: {err}")))?;
            builder = builder.proxy(parsed);
        }
    }
    Ok(builder.build())
}

pub fn http_get(agent: &ureq::Agent, url: &str) -> Result<String> {
    match agent.get(url).call() {
        Ok(response) => response
            .into_string()
            .map_err(|err| SnapreadError::Http(format!("读取响应失败: {err}"))),
        Err(ureq::Error::Status(code, response)) => {
            let body = response.into_string().unwrap_or_default();
            Err(SnapreadError::Http(format!(
                "HTTP {code}: {}",
                truncate_text(&body, 300)
            )))
        }
        Err(err) => Err(SnapreadError::Http(err.to_string())),
    }
}

pub fn http_post_json(
    agent: &ureq::Agent,
    url: &str,
    authorization: Option<&str>,
    body: &Value,
) -> Result<String> {
    let payload = serde_json::to_string(body)
        .map_err(|err| SnapreadError::Parse(format!("序列化请求失败: {err}")))?;
    let mut request = agent
        .post(url)
        .set("Content-Type", "application/json")
        .set("Accept", "application/json");
    if let Some(token) = authorization {
        request = request.set("Authorization", token);
    }
    match request.send_string(&payload) {
        Ok(response) => response
            .into_string()
            .map_err(|err| SnapreadError::Http(format!("读取响应失败: {err}"))),
        Err(ureq::Error::Status(code, response)) => {
            let body = response.into_string().unwrap_or_default();
            Err(SnapreadError::Http(format!(
                "HTTP {code}: {}",
                truncate_text(&body, 300)
            )))
        }
        Err(err) => Err(SnapreadError::Http(err.to_string())),
    }
}

pub fn join_url(base_url: &str, endpoint: &str) -> String {
    format!(
        "{}/{}",
        base_url.trim().trim_end_matches('/'),
        endpoint.trim().trim_start_matches('/')
    )
}

pub fn validate_chat_config(config: &LlmConfig) -> Result<()> {
    if config.base_url.trim().is_empty() {
        return Err(SnapreadError::Config("LLM base_url 未配置".into()));
    }
    if config.endpoint.trim().is_empty() {
        return Err(SnapreadError::Config("LLM endpoint 未配置".into()));
    }
    if config.model.trim().is_empty() {
        return Err(SnapreadError::Config(
            "LLM model 未配置（请设置 ocr.llm.model 或 translate.llm.model）".into(),
        ));
    }
    Ok(())
}

pub fn require_api_key(config: &LlmConfig, override_key: Option<&str>) -> Result<String> {
    if let Some(key) = override_key {
        if !key.trim().is_empty() {
            return Ok(key.to_string());
        }
    }
    if config.api_key_env.trim().is_empty() {
        return Err(SnapreadError::Config("LLM api_key_env 未配置".into()));
    }
    match std::env::var(&config.api_key_env) {
        Ok(value) if !value.trim().is_empty() => Ok(value),
        _ => Err(SnapreadError::Config(format!(
            "缺少 API key：请设置环境变量 {}",
            config.api_key_env
        ))),
    }
}

pub fn api_key_env_present(config: &LlmConfig) -> bool {
    !config.api_key_env.trim().is_empty()
        && std::env::var(&config.api_key_env)
            .map(|value| !value.trim().is_empty())
            .unwrap_or(false)
}

pub fn extract_message_content(response: &Value) -> Result<String> {
    let choice = response
        .get("choices")
        .and_then(|value| value.get(0))
        .ok_or_else(|| SnapreadError::Parse("LLM 响应缺少 choices[0]".into()))?;
    if choice.get("finish_reason").and_then(|value| value.as_str()) == Some("length") {
        return Err(SnapreadError::Backend("LLM 输出被 max_tokens 截断".into()));
    }
    let content = choice
        .get("message")
        .and_then(|value| value.get("content"))
        .ok_or_else(|| SnapreadError::Parse("LLM 响应缺少 message.content".into()))?;
    match content {
        Value::String(text) => Ok(text.clone()),
        Value::Array(parts) => {
            let mut out = String::new();
            for part in parts {
                if let Some(text) = part.get("text").and_then(|value| value.as_str()) {
                    out.push_str(text);
                } else if let Some(text) = part.as_str() {
                    out.push_str(text);
                }
            }
            Ok(out)
        }
        _ => Err(SnapreadError::Parse(
            "LLM 响应 message.content 类型不支持".into(),
        )),
    }
}

pub fn chat_completion(config: &LlmConfig, api_key: &str, body: &Value) -> Result<String> {
    validate_chat_config(config)?;
    let url = join_url(&config.base_url, &config.endpoint);
    let agent = build_agent(config.proxy_mode, &config.proxy, config.timeout_ms)?;
    let authorization = format!("Bearer {api_key}");
    let raw = http_post_json(&agent, &url, Some(&authorization), body)?;
    let value: Value = serde_json::from_str(&raw)
        .map_err(|err| SnapreadError::Parse(format!("LLM 响应不是合法 JSON: {err}")))?;
    let content = extract_message_content(&value)?;
    if content.trim().is_empty() {
        return Err(SnapreadError::Backend("LLM 返回空内容".into()));
    }
    Ok(content)
}

pub fn encode_image_data_url(path: &std::path::Path) -> Result<String> {
    let bytes = std::fs::read(path)
        .map_err(|err| SnapreadError::io(format!("读取图片失败: {}", path.display()), err))?;
    let mime = match path
        .extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| ext.to_ascii_lowercase())
        .as_deref()
    {
        Some("jpg") | Some("jpeg") => "image/jpeg",
        Some("webp") => "image/webp",
        _ => "image/png",
    };
    let encoded = base64::engine::general_purpose::STANDARD.encode(bytes);
    Ok(format!("data:{mime};base64,{encoded}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn join_url_normalizes_slashes() {
        assert_eq!(
            join_url("https://api.deepseek.com/", "/chat/completions"),
            "https://api.deepseek.com/chat/completions"
        );
        assert_eq!(
            join_url("http://127.0.0.1:8080/v1", "chat/completions"),
            "http://127.0.0.1:8080/v1/chat/completions"
        );
    }

    #[test]
    fn custom_proxy_requires_url() {
        assert!(build_agent(ProxyMode::Custom, "", 1000).is_err());
        assert!(build_agent(ProxyMode::Custom, "ftp://127.0.0.1:12334", 1000).is_err());
        assert!(build_agent(ProxyMode::Custom, "http://127.0.0.1:12334", 1000).is_ok());
    }

    #[test]
    fn extract_content_string_and_array() {
        let string_resp = json!({
            "choices": [{"message": {"content": "hello"}, "finish_reason": "stop"}]
        });
        assert_eq!(extract_message_content(&string_resp).unwrap(), "hello");

        let array_resp = json!({
            "choices": [{"message": {"content": [
                {"type": "text", "text": "he"},
                {"type": "text", "text": "llo"}
            ]}}]
        });
        assert_eq!(extract_message_content(&array_resp).unwrap(), "hello");

        let truncated = json!({
            "choices": [{"message": {"content": "x"}, "finish_reason": "length"}]
        });
        assert!(extract_message_content(&truncated).is_err());
        assert!(extract_message_content(&json!({})).is_err());
    }

    #[test]
    fn api_key_resolution_errors() {
        let cfg = LlmConfig {
            api_key_env: "SNAPREAD_TEST_MISSING_KEY_ABC".into(),
            ..Default::default()
        };
        let err = require_api_key(&cfg, None).unwrap_err();
        assert!(err.to_string().contains("SNAPREAD_TEST_MISSING_KEY_ABC"));
        assert_eq!(require_api_key(&cfg, Some("k")).unwrap(), "k");
    }

    #[test]
    fn chat_config_validation() {
        let mut cfg = LlmConfig::default();
        assert!(validate_chat_config(&cfg).is_err());
        cfg.model = "m".into();
        assert!(validate_chat_config(&cfg).is_ok());
        cfg.base_url.clear();
        assert!(validate_chat_config(&cfg).is_err());
    }
}
