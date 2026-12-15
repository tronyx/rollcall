//! Optional LLM-assisted extraction through the Claude Messages API.
//!
//! Only runs when Claude is the AI step (Settings, or `ANTHROPIC_API_KEY`). For product pages it runs when
//! the deterministic extractors left important fields empty, and only fills
//! gaps; it never overrides values found in structured data.

use super::{draft::Draft, label};
use crate::config::LlmConfig;
use anyhow::{Context, Result, anyhow, bail};
use reqwest::Client;
use serde_json::{Value, json};
use std::time::Duration;

const API_VERSION: &str = "2026-10-21";
/// Page text sent to the model. Product specs are near the top of the visible
/// text; capping keeps requests fast and cheap.
pub const MAX_PAGE_CHARS: usize = 60_000;

/// What the model is told. The material codes are the ones on this
/// install's list (`known`), which people add to, so the model answers with
/// a code the list has when one fits and with the material's usual code
/// when none does.
pub(super) fn system_prompt(known: &[String]) -> String {
    let codes = if known.is_empty() {
        "its usual short code in capitals, such as PLA, PETG-CF or PCTG".to_string()
    } else {
        format!(
            "one of these codes when one fits: {}. For a material that isn't among them, give \
             its usual short code in capitals (letters, digits, + and -, such as PCTG or PPS-CF)",
            known.join(", ")
        )
    };
    format!(
        "You extract 3D printer filament product data from web page text. \
         Return only values that the page states or that are unambiguous from the product title. \
         Use null for anything not stated; do not guess typical values for the material. \
         material_code is the filament's material: {codes}, or null. \
         Temperatures are in °C, speeds in mm/s, drying_time_min in minutes, \
         nominal_weight_g is net filament weight in grams."
    )
}

pub struct LlmExtractor {
    client: Client,
    cfg: LlmConfig,
}

impl LlmExtractor {
    pub fn new(cfg: LlmConfig) -> Result<Self> {
        let client = Client::builder().timeout(Duration::from_secs(90)).build()?;
        Ok(Self { client, cfg })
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

    /// Reads a filament's label from photos of it.
    pub async fn read_label(
        &self,
        photos: &[label::Checked],
        materials: &[String],
    ) -> Result<Draft> {
        self.ask(
            label::claude_content(photos),
            label::system_prompt(materials),
            label::schema(),
        )
        .await
    }

    /// Fills in a filament's details from the text that OCR read off photos
    /// of its label. No photos are sent.
    pub async fn read_label_text(&self, text: &str, materials: &[String]) -> Result<Draft> {
        self.ask(
            json!(label::text_message(text)),
            label::text_system_prompt(materials),
            label::schema(),
        )
        .await
    }

    async fn ask(&self, content: Value, system: String, schema: Value) -> Result<Draft> {
        let supports_fallbacks = ["claude-opus-5", "claude-fable-5", "claude-sonnet-5-5"]
            .iter()
            .any(|p| self.cfg.model.starts_with(p));

        let mut body = json!({
            "model": self.cfg.model,
            "max_tokens": 4096,
            "system": system,
            "output_config": {
                "effort": "low",
                "format": { "type": "json_schema", "schema": schema }
            },
            "messages": [{
                "role": "user",
                "content": content
            }]
        });
        let mut req = self
            .client
            .post(format!(
                "{}/v1/messages",
                self.cfg.base_url.trim_end_matches('/')
            ))
            .header("x-api-key", &self.cfg.api_key)
            .header("anthropic-version", API_VERSION)
            .header("content-type", "application/json");
        if supports_fallbacks {
            // Re-runs on another model if a safety classifier declines.
            body["fallbacks"] = json!("default");
            req = req.header("anthropic-beta", "server-side-fallback-2026-07-01");
        }

        // The body is written out here; the JSON (with any photos in it)
        // needn't wait for the answer too.
        let req = req.json(&body);
        drop(body);
        let resp = req.send().await.context("calling Claude API")?;
        let status = resp.status();
        let payload: Value = resp.json().await.context("reading Claude API response")?;
        if !status.is_success() {
            let msg = payload["error"]["message"]
                .as_str()
                .unwrap_or("unknown error");
            bail!("Claude API returned {status}: {msg}");
        }
        match payload["stop_reason"].as_str() {
            Some("refusal") => bail!("model declined the request"),
            Some("max_tokens") => bail!("model output was cut off"),
            _ => {}
        }
        let text = payload["content"]
            .as_array()
            .and_then(|blocks| {
                blocks
                    .iter()
                    .find(|b| b["type"] == "text")
                    .and_then(|b| b["text"].as_str())
            })
            .ok_or_else(|| anyhow!("no text block in Claude response"))?;
        serde_json::from_str::<Draft>(text).context("parsing structured output")
    }
}

pub(super) fn schema() -> Value {
    let s = json!({ "type": ["string", "null"] });
    let i = json!({ "type": ["integer", "null"] });
    let n = json!({ "type": ["number", "null"] });
    let props = json!({
        "title": s, "brand_name": s, "material_code": s, "product_name": s,
        "color_name": s, "color_hex": s, "image_url": s,
        "diameter_mm": n, "nominal_weight_g": n, "price": n, "currency": s,
        "nozzle_temp_min_c": i, "nozzle_temp_max_c": i,
        "bed_temp_min_c": i, "bed_temp_max_c": i,
        "print_speed_min_mm_s": i, "print_speed_max_mm_s": i,
        "drying_temp_c": i, "drying_time_min": i
    });
    let required: Vec<&String> = props.as_object().unwrap().keys().collect();
    json!({
        "type": "object",
        "properties": props,
        "required": required,
        "additionalProperties": false
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_prompt_lists_this_installs_materials() {
        let prompt = system_prompt(&["PLA".into(), "PCTG".into(), "MY-BLEND".into()]);
        assert!(prompt.contains("PLA, PCTG, MY-BLEND"), "{prompt}");
        assert!(prompt.contains("isn't among them"), "{prompt}");
        // With no list to go by, it still asks for a code.
        let prompt = system_prompt(&[]);
        assert!(prompt.contains("usual short code"), "{prompt}");
        assert!(!prompt.contains("one of these"), "{prompt}");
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
                    "stop_reason": "end_turn",
                    "content": [{ "type": "text", "text": "{\"lot_number\": \"B123\"}" }]
                }))
            },
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let ex = LlmExtractor::new(LlmConfig {
            api_key: "k".into(),
            model: "test-model".into(),
            base_url: format!("http://{addr}"),
        })
        .unwrap();
        let d = ex
            .read_label_text("eSUN PLA+\nLOT B123", &["PLA".into()])
            .await
            .unwrap();
        assert_eq!(d.lot_number.as_deref(), Some("B123"));
        let (method, path, body) = seen.lock().unwrap().clone().unwrap();
        assert_eq!(method, Method::POST);
        assert_eq!(path, "/v1/messages");
        let content = &body["messages"][0]["content"];
        let text = content.as_str().expect("a plain string message");
        assert!(
            text.contains("\n<label_text>\neSUN PLA+\nLOT B123\n</label_text>"),
            "the text is fenced: {text}"
        );
        assert!(!body.to_string().contains("\"image\""), "{body}");
        assert_eq!(
            body["output_config"]["format"]["schema"]["properties"]["lot_number"]["type"],
            json!(["string", "null"])
        );
        assert_eq!(
            body["system"].as_str().unwrap(),
            label::text_system_prompt(&["PLA".into()])
        );
    }
}
