use crate::workspace::Result;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{collections::HashMap, time::Duration};

#[derive(Debug, Serialize, Deserialize, Clone, Default)]
pub struct LocalModel {
    pub name: String,
    #[serde(default)]
    pub size: u64,
    /// Raw `details.parameter_size` from Ollama (e.g. "8.2B"), when reported.
    #[serde(default)]
    pub parameter_size: Option<String>,
    #[serde(default)]
    pub quantization_level: Option<String>,
}

#[derive(Debug, Deserialize, Default)]
struct TagsEntry {
    name: String,
    #[serde(default)]
    size: u64,
    #[serde(default)]
    details: TagsDetails,
}

#[derive(Debug, Deserialize, Default)]
struct TagsDetails {
    #[serde(default)]
    parameter_size: Option<String>,
    #[serde(default)]
    quantization_level: Option<String>,
}

pub async fn unload_model(base_url: &str, model: &str) -> Result<()> {
    let client = reqwest::Client::builder().timeout(Duration::from_secs(4))
        .build().map_err(|e| e.to_string())?;
    let response = client.post(format!("{}/api/generate", base_url.trim_end_matches('/')))
        .json(&json!({"model": model, "keep_alive": 0, "stream": false}))
        .send().await.map_err(|e| e.to_string())?;
    if !response.status().is_success() {
        return Err(format!("Ollama unload returned {}", response.status()));
    }
    Ok(())
}

pub async fn list_models(base_url: &str) -> Result<Vec<LocalModel>> {
    let client = reqwest::Client::builder().timeout(Duration::from_secs(8))
        .build().map_err(|e| e.to_string())?;
    let response = client.get(format!("{}/api/tags", base_url.trim_end_matches('/')))
        .send().await.map_err(|e| format!("Cannot reach Ollama. Make sure it is running. {e}"))?;
    if !response.status().is_success() { return Err(format!("Ollama returned {}", response.status())); }
    let body: Value = response.json().await.map_err(|e| e.to_string())?;
    let entries: Vec<TagsEntry> = serde_json::from_value(body["models"].clone()).map_err(|e| e.to_string())?;
    Ok(entries.into_iter().map(|entry| LocalModel {
        name: entry.name,
        size: entry.size,
        parameter_size: entry.details.parameter_size,
        quantization_level: entry.details.quantization_level,
    }).collect())
}

// The agent stores a common chat transcript. Translate it at the provider boundary.
pub fn chat_payload(model: &str, messages: &[Value], tools: Value, context_size: u32) -> Result<Value> {
    let mut names = HashMap::<String, String>::new();
    let mut translated = Vec::new();
    for message in messages {
        let mut item = json!({"role":message["role"], "content":message["content"].as_str().unwrap_or("")});
        if let Some(calls) = message["tool_calls"].as_array() {
            let mut local_calls = Vec::new();
            for call in calls {
                let name = call["function"]["name"].as_str().ok_or("Missing tool name")?;
                let id = call["id"].as_str().ok_or("Missing tool ID")?;
                names.insert(id.into(), name.into());
                let args = call["function"]["arguments"].as_str().ok_or("Invalid tool arguments")?;
                let args: Value = serde_json::from_str(args).map_err(|e| e.to_string())?;
                local_calls.push(json!({"function":{"name":name,"arguments":args}}));
            }
            item["tool_calls"] = json!(local_calls);
        }
        if message["role"] == "tool" {
            let id = message["tool_call_id"].as_str().ok_or("Missing tool result ID")?;
            let name = names.get(id).ok_or("Unknown tool result ID")?;
            item["tool_name"] = json!(name);
        }
        translated.push(item);
    }
    Ok(json!({"model":model,"messages":translated,"tools":tools,"stream":true,"think":true,
        "options":{"num_ctx":context_size.clamp(2048, 32768)}}))
}

pub fn normalize_response(body: Value, turn: usize) -> Result<Value> {
    if let Some(error) = body["error"].as_str() { return Err(format!("Ollama: {error}")); }
    let msg = &body["message"];
    if msg.is_null() { return Err("Ollama response has no message".into()); }
    let mut normalized = json!({"role":"assistant","content":msg["content"].as_str().unwrap_or("")});
    if let Some(thinking) = msg["thinking"].as_str() {
        if !thinking.is_empty() { normalized["reasoning_content"] = json!(thinking); }
    }
    if let Some(calls) = msg["tool_calls"].as_array() {
        let mut converted = Vec::new();
        for (index, call) in calls.iter().enumerate() {
            let name = call["function"]["name"].as_str().ok_or("Ollama returned a tool without a name")?;
            let args = &call["function"]["arguments"];
            let arguments = args.as_str().map(str::to_owned).unwrap_or_else(|| args.to_string());
            converted.push(json!({"id":format!("ollama-{turn}-{index}"),"type":"function",
                "function":{"name":name,"arguments":arguments}}));
        }
        if !converted.is_empty() { normalized["tool_calls"] = json!(converted); }
    }
    Ok(json!({"choices":[{"message":normalized}]}))
}
