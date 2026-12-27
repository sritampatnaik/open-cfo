//! Schema-constrained tasks shared by OpenAI Responses and local Ollama.
use super::{INVALID, Provider, RESPONSES, Timeout};
use crate::{Error, Result};
use serde_json::{Value, json};

pub(super) const CHAT: &str = "http://127.0.0.1:11434/api/chat";
const SHOW: &str = "http://127.0.0.1:11434/api/show";
const UNAVAILABLE: Error = Error::Invalid(
    "Cannot run this Ollama model. Check that Ollama is running and the model is installed locally.",
);

pub(super) fn local_client(timeout: Timeout) -> impl FnMut(&'static str, Value) -> Result<Value> {
    // Never inherit a system proxy, follow redirects or attach an OpenAI key.
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .proxy(None)
        .max_redirects(0)
        .build()
        .into();
    let mut checked = String::new();
    let unavailable = move |error: ureq::Error| match error {
        ureq::Error::Timeout(_) if matches!(timeout, Timeout::ChatDeadline(_)) => {
            Error::Invalid("Ollama timed out. Try a smaller model or choose Built-in.")
        }
        _ => UNAVAILABLE,
    };
    move |endpoint, body| {
        if endpoint != CHAT {
            return Err(UNAVAILABLE);
        }
        let model = body["model"].as_str().ok_or(UNAVAILABLE)?;
        let tools = body.get("tools").is_some();
        // A local alias may be changed while a chat turn is in flight. Verify
        // again before sending retrieved results, not just the initial prompt.
        if checked != model || tools {
            let detail: Value = agent
                .post(SHOW)
                .config()
                .timeout_global(Some(timeout.remaining()?))
                .build()
                .send_json(json!({"model":model}))
                .map_err(unavailable)?
                .body_mut()
                .with_config()
                .limit(2_000_000)
                .read_json()
                .map_err(|_| UNAVAILABLE)?;
            verify_local(model, &detail)?;
            if tools
                && detail["capabilities"]
                    .as_array()
                    .is_some_and(|items| !items.iter().any(|c| c == "tools"))
            {
                return Err(Error::Invalid(
                    "Choose an Ollama model with tool support, such as qwen3:4b.",
                ));
            }
            checked = model.to_owned();
        }
        agent
            .post(CHAT)
            .config()
            .timeout_global(Some(timeout.remaining()?))
            .build()
            .send_json(body)
            .map_err(unavailable)?
            .body_mut()
            .with_config()
            .limit(2_000_000)
            .read_json()
            .map_err(|_| INVALID)
    }
}

fn verify_local(model: &str, details: &Value) -> Result<()> {
    if model.to_ascii_lowercase().contains("cloud")
        || !details["remote_host"].is_null()
        || !details["remote_model"].is_null()
        || !details["model_info"].is_object()
        || details["details"]["format"] != "gguf"
    {
        return Err(Error::Invalid(
            "Choose a locally installed Ollama model, not a cloud model.",
        ));
    }
    Ok(())
}

pub(super) fn request(
    provider: Provider,
    model: &str,
    instructions: &str,
    input: &str,
    schema: Value,
    mut send: impl FnMut(&'static str, Value) -> Result<Value>,
) -> Result<Value> {
    let output = match provider {
        Provider::OpenAI => {
            let response = send(
                RESPONSES,
                json!({
                    "model":model, "store":false, "reasoning":{"effort":"low"},
                    "instructions":instructions, "input":input, "max_output_tokens":32768,
                    "text":{"format":{"type":"json_schema","name":"result","strict":true,"schema":schema}}
                }),
            )?;
            if response["status"] != "completed" {
                return Err(INVALID);
            }
            let mut messages = response["output"]
                .as_array()
                .ok_or(INVALID)?
                .iter()
                .filter(|item| item["type"] == "message");
            let content = messages.next().ok_or(INVALID)?["content"]
                .as_array()
                .ok_or(INVALID)?;
            if messages.next().is_some()
                || content.len() != 1
                || content[0]["type"] != "output_text"
            {
                return Err(INVALID);
            }
            content[0]["text"].clone()
        }
        Provider::Ollama => {
            let response = send(
                CHAT,
                json!({
                    "model":model, "stream":false, "format":schema, "options":{"temperature":0},
                    "messages":[{"role":"system","content":instructions},{"role":"user","content":input}]
                }),
            )?;
            if response["done"] != true
                || response["done_reason"] == "length"
                || response["message"]["role"] != "assistant"
            {
                return Err(INVALID);
            }
            response["message"]["content"].clone()
        }
    };
    serde_json::from_str(output.as_str().ok_or(INVALID)?).map_err(|_| INVALID)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_models_require_local_metadata_before_chat() {
        let mut details = json!({"model_info":{}, "details":{"format":"gguf"}});
        assert!(verify_local("qwen3:4b", &details).is_ok());
        assert!(verify_local("test:cloud", &details).is_err());
        assert!(verify_local("test", &json!({})).is_err());
        details["remote_host"] = json!("https://example.com");
        assert!(verify_local("test", &details).is_err());
    }
}
