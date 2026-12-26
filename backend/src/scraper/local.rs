//! The AI step on a model you run yourself, through the OpenAI-compatible
//! chat API that Ollama, llama.cpp, LM Studio, vLLM and others serve. It
//! asks the same questions as the Claude step and fills the same gaps.

use super::{
    draft::Draft,
    label,
    llm::{schema, system_prompt},
};
use crate::net::{HOSTED_ONLY, Reach};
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
        Ok(Self::with_client(cfg, Self::client_builder().build()?))
    }

    /// The client the model is asked with, before it is built. A model on
    /// a home server can take a while. On a hosted Rollcall the server has
    /// to be on the internet, however its name resolves and wherever it
    /// redirects to.
    pub fn client_builder() -> reqwest::ClientBuilder {
        Reach::for_settings()
            .client(Client::builder())
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(300))
    }

    /// For tests, which add to [`LocalExtractor::client_builder`].
    #[doc(hidden)]
    pub fn with_client(cfg: LocalConfig, client: Client) -> Self {
        Self { client, cfg }
    }

    pub async fn extract(&self, url: &str, page_text: &str, materials: &[String]) -> Result<Draft> {
        self.ask(
            json!(format!(
                "Product page URL: {url}\n\nPage text:\n{page_text}"
            )),
            system_prompt(materials),
            schema(),
        )
        .await
    }

    /// Reads a filament's label from photos of it. The model has to take
    /// pictures (a vision model); one that doesn't says so in its error.
    pub async fn read_label(
        &self,
        photos: &[label::Checked],
        materials: &[String],
    ) -> Result<Draft> {
        self.ask(
            label::openai_content(photos),
            label::system_prompt(materials),
            label::schema(),
        )
        .await
    }

    /// Fills in a filament's details from the text that OCR read off photos
    /// of its label. No photos are sent, so any model will do.
    pub async fn read_label_text(&self, text: &str, materials: &[String]) -> Result<Draft> {
        self.ask(
            json!(label::text_message(text)),
            label::text_system_prompt(materials),
            label::schema(),
        )
        .await
    }

    async fn ask(&self, content: Value, system: String, schema: Value) -> Result<Draft> {
        let body = json!({
            "model": self.cfg.model,
            "temperature": 0,
            "stream": false,
            "messages": [
                { "role": "system", "content": system },
                { "role": "user", "content": content }
            ],
            "response_format": {
                "type": "json_schema",
                "json_schema": { "name": "filament", "strict": true, "schema": schema }
            }
        });
        let chat = chat_url(&self.cfg.url);
        // The client checks names as it connects; an address written out
        // is checked here. Nothing is sent to one that is refused.
        if refuses(&chat) {
            bail!(HOSTED_ONLY);
        }
        let mut req = self.client.post(chat).json(&body);
        // The body is written out above; the JSON (with any photos in it)
        // needn't wait for the answer too.
        drop(body);
        if let Some(key) = self.cfg.api_key.as_deref().filter(|k| !k.is_empty()) {
            req = req.bearer_auth(key);
        }
        let resp = match req.send().await {
            Ok(resp) => resp,
            // Refused before anything connected: the reason is all there is.
            Err(e) if crate::net::is_hosted_refusal(&e) => bail!(HOSTED_ONLY),
            Err(e) => return Err(e).context("calling the local model"),
        };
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

/// Whether the model server's address is one a hosted Rollcall doesn't
/// connect to, as far as the address itself says: a local network address
/// or name (`http://localhost:11434`, `http://192.168.1.10:11434`). False
/// when this Rollcall isn't hosted. A name that only resolves to such an
/// address is refused by the client when it connects.
pub fn refuses(url: &str) -> bool {
    let reach = Reach::for_settings();
    reach != Reach::Anywhere
        && url::Url::parse(url.trim()).map_or(true, |u| reach.refuses_literal(&u))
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

    #[tokio::test]
    async fn label_text_goes_as_one_text_message_with_the_label_schema() {
        use axum::{
            Json, Router,
            http::{Method, Uri},
        };
        use std::sync::{Arc, Mutex};
        let seen: Arc<Mutex<Option<(Method, String, Value)>>> = Arc::default();
        let store = seen.clone();
        // A fallback, not a plain route call, which the OpenAPI test refuses.
        // The method and path are checked below.
        let app = Router::new().fallback(
            move |method: Method, uri: Uri, Json(body): Json<Value>| async move {
                *store.lock().unwrap() = Some((method, uri.path().to_string(), body));
                Json(json!({
                    "choices": [{
                        "finish_reason": "stop",
                        "message": { "content": "{\"lot_number\": \"B123\"}" }
                    }]
                }))
            },
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let ex = LocalExtractor::new(LocalConfig {
            url: format!("http://{addr}"),
            model: "m".into(),
            api_key: None,
        })
        .unwrap();
        let d = ex
            .read_label_text("eSUN PLA+\nLOT B123", &["PLA".into()])
            .await
            .unwrap();
        assert_eq!(d.lot_number.as_deref(), Some("B123"));
        let (method, path, body) = seen.lock().unwrap().clone().unwrap();
        assert_eq!(method, Method::POST);
        assert_eq!(path, "/v1/chat/completions");
        let user = &body["messages"][1];
        let text = user["content"].as_str().expect("a plain string message");
        assert!(
            text.contains("\n<label_text>\neSUN PLA+\nLOT B123\n</label_text>"),
            "the text is fenced: {text}"
        );
        assert!(!body.to_string().contains("image_url"), "{body}");
        assert_eq!(
            body["response_format"]["json_schema"]["schema"]["properties"]["lot_number"]["type"],
            json!(["string", "null"])
        );
        assert_eq!(
            body["messages"][0]["content"].as_str().unwrap(),
            label::text_system_prompt(&["PLA".into()])
        );
    }
}
