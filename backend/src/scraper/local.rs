//! The AI step on a model you run yourself, through the OpenAI-compatible
//! chat API that Ollama, llama.cpp, LM Studio, vLLM and others serve. It
//! asks the same questions as the Claude step and fills the same gaps.

use super::{
    draft::Draft,
    llm::{PHOTO_PROMPT, SYSTEM_PROMPT, schema},
};
use anyhow::{Context, Result, anyhow, bail};
use reqwest::Client;
use serde_json::{Value, json};
use std::time::Duration;

#[derive(Debug, Clone)]
pub struct LocalConfig {
    /// The server's address, like `http://ollama:11434`, with or without `/v1`.
    pub url: String,
    pub model: String,
    /// Sent as a bearer token, for servers that want one.
    pub api_key: Option<String>,
}

pub struct LocalExtractor {
    client: Client,
    cfg: LocalConfig,
}

impl LocalExtractor {
    pub fn new(cfg: LocalConfig) -> Result<Self> {
        // A model on a home server can take a while, more so with a photo.
        let client = Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(300))
            .build()?;
        Ok(Self { client, cfg })
    }

    pub async fn extract(&self, url: &str, page_text: &str) -> Result<Draft> {
        self.ask(json!(format!(
            "Product page URL: {url}\n\nPage text:\n{page_text}"
        )))
        .await
    }

    /// Reads a photo of a spool or box label. The model has to take images
    /// (a vision model, such as Qwen2.5-VL or Llama 3.2 Vision).
    pub async fn extract_image(&self, media_type: &str, image: &[u8]) -> Result<Draft> {
        use base64::Engine;
        let data = base64::engine::general_purpose::STANDARD.encode(image);
        self.ask(json!([
            { "type": "text", "text": PHOTO_PROMPT },
            { "type": "image_url", "image_url": { "url": format!("data:{media_type};base64,{data}") } }
        ]))
        .await
    }

    async fn ask(&self, content: Value) -> Result<Draft> {
        let body = json!({
            "model": self.cfg.model,
            "temperature": 0,
            "stream": false,
            "messages": [
                { "role": "system", "content": SYSTEM_PROMPT },
                { "role": "user", "content": content }
            ],
            "response_format": {
                "type": "json_schema",
                "json_schema": { "name": "filament", "strict": true, "schema": schema() }
            }
        });
        let mut req = self.client.post(chat_url(&self.cfg.url)).json(&body);
        if let Some(key) = self.cfg.api_key.as_deref().filter(|k| !k.is_empty()) {
            req = req.bearer_auth(key);
        }
        let resp = req.send().await.context("calling the local model")?;
        let status = resp.status();
        let payload: Value = resp
            .json()
            .await
            .context("reading the local model's answer")?;
        if !status.is_success() {
            let msg = payload["error"]["message"]
                .as_str()
                .or_else(|| payload["error"].as_str())
                .unwrap_or("unknown error");
            bail!("the local model returned {status}: {msg}");
        }
        let choice = &payload["choices"][0];
        if choice["finish_reason"] == "length" {
            bail!("the local model's answer was cut off");
        }
        let text = choice["message"]["content"]
            .as_str()
            .ok_or_else(|| anyhow!("no answer from the local model"))?;
        parse_answer(text)
    }
}

/// `…/v1/chat/completions` under the address given, which may already end
/// in `/v1`.
fn chat_url(url: &str) -> String {
    let base = url.trim().trim_end_matches('/');
    if base.ends_with("/v1") {
        format!("{base}/chat/completions")
    } else {
        format!("{base}/v1/chat/completions")
    }
}

/// The JSON in an answer. Some servers ignore the schema and wrap it in a
/// code fence or a sentence, so the outermost braces are tried too.
fn parse_answer(text: &str) -> Result<Draft> {
    if let Ok(d) = serde_json::from_str::<Draft>(text.trim()) {
        return Ok(d);
    }
    let (start, end) = (text.find('{'), text.rfind('}'));
    match (start, end) {
        (Some(s), Some(e)) if s < e => serde_json::from_str::<Draft>(&text[s..=e])
            .context("reading the local model's answer as filament data"),
        _ => bail!("the local model didn't answer with filament data"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chat_urls() {
        assert_eq!(
            chat_url("http://ollama:11434"),
            "http://ollama:11434/v1/chat/completions"
        );
        assert_eq!(
            chat_url("http://ollama:11434/v1/"),
            "http://ollama:11434/v1/chat/completions"
        );
    }

    #[test]
    fn answers_in_fences_are_read() {
        let d = parse_answer("Here you go:\n```json\n{\"brand_name\": \"eSUN\"}\n```").unwrap();
        assert_eq!(d.brand_name.as_deref(), Some("eSUN"));
        assert!(parse_answer("no idea").is_err());
    }
}
