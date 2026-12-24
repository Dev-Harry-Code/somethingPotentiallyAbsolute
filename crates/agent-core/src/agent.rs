use crate::{ollama, workspace::{FileAction, Result, Workspace}};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{collections::VecDeque, sync::atomic::{AtomicBool, Ordering}, time::Duration};

async fn request_model(
    client: &reqwest::Client,
    config: &ModelConfig,
    payload: &Value,
    notify: &(dyn Fn(&str) + Send + Sync),
) -> Result<Value> {
    let endpoint = if config.provider == Provider::Ollama { "/api/chat" } else { "/chat/completions" };
    let url = format!("{}{endpoint}", config.base_url.trim_end_matches('/'));
    for attempt in 0..=3 {
        let mut request = client.post(&url).json(payload);
        if config.provider != Provider::Ollama { request = request.bearer_auth(&config.api_key); }
        let response = request.send().await;
        let response = match response {
            Ok(response) => response,
            Err(e) if attempt < 3 && (e.is_timeout() || e.is_connect()) => {
                let delay = retry_delay(attempt, None);
                notify(&format!("Connection interrupted · retry {}/3", attempt + 1));
                tokio::time::sleep(delay).await;
                continue;
            }
            Err(e) => return Err(e.to_string()),
        };
        let status = response.status();
        if matches!(status.as_u16(), 408 | 429 | 502 | 503 | 504) && attempt < 3 {
            let retry_after = response.headers().get(reqwest::header::RETRY_AFTER)
                .and_then(|v| v.to_str().ok()).and_then(|v| v.parse::<u64>().ok());
            let delay = retry_delay(attempt, retry_after);
            notify(&format!("Model unavailable · retry {}/3", attempt + 1));
            tokio::time::sleep(delay).await;
            continue;
        }
        let text = response.text().await.map_err(|e| e.to_string())?;
        let body: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
        if !status.is_success() {
            let detail = body["error"]["message"].as_str()
                .or_else(|| body["error"].as_str())
                .map(str::to_owned)
                .unwrap_or_else(|| if text.is_empty() { "Request failed".into() } else { text.chars().take(500).collect() });
            return Err(format!("Model API {status}: {detail}"));
        }
        if body.is_null() { return Err("Model API returned an invalid JSON response".into()); }
        return Ok(body);
    }
    Err("Model retry limit reached".into())
}

fn retry_delay(attempt: u32, retry_after: Option<u64>) -> Duration {
    let jitter = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default().subsec_millis() % 250;
    Duration::from_secs(retry_after.unwrap_or(1 << attempt).clamp(1, 30))
        + Duration::from_millis(u64::from(jitter))
}

#[derive(Clone, Serialize, Deserialize, Default)]
pub struct Session {
    pub messages: Vec<Value>,
    pending: VecDeque<ToolCall>,
}
#[derive(Clone, Serialize, Deserialize)]
struct ToolCall { id: String, function: Function }
#[derive(Clone, Serialize, Deserialize)]
struct Function { name: String, arguments: String }

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Provider {
    #[default]
    OpenAiCompatible,
    Ollama,
}
#[derive(Clone, Default)]
pub struct ModelConfig {
    pub base_url: String,
    pub model: String,
    pub api_key: String,
    pub provider: Provider,
    pub context_size: u32,
}
#[derive(Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum Outcome {
    Done,
    Approval { id: String, action: FileAction },
    Cancelled,
}

fn tools() -> Value {
    let definitions = [
        ("list_files", "List files in a workspace directory. Empty path means root.", vec![("path", "string")]),
        ("read_file", "Read a UTF-8 workspace file. Use optional line ranges for large files.", vec![("path", "string")]),
        ("write_file", "Create or replace a workspace file. Requires user approval.", vec![("path", "string"), ("content", "string")]),
        ("edit_file", "Replace one unique occurrence of text in a file. Requires approval.", vec![("path", "string"), ("old", "string"), ("new", "string")]),
        ("run_command", "Run a program with arguments in the workspace. Requires approval.", vec![("program", "string"), ("args", "array")]),
        ("read_skill", "Read the instructions for an installed project skill.", vec![("name", "string")]),
    ];
    Value::Array(definitions.into_iter().map(|(name, description, fields)| {
        let mut properties = serde_json::Map::new();
        let mut required = Vec::new();
        for (field, ty) in fields {
            let schema = if ty == "array" { json!({"type":"array","items":{"type":"string"}}) } else { json!({"type":ty}) };
            properties.insert(field.into(), schema);
            required.push(field);
        }
        if name == "read_file" {
            properties.insert("start_line".into(), json!({"type":"integer","minimum":1}));
            properties.insert("end_line".into(), json!({"type":"integer","minimum":1}));
        }
        json!({"type":"function","function":{"name":name,"description":description,
            "parameters":{"type":"object","properties":properties,"required":required,"additionalProperties":false}}})
    }).collect())
}

fn action(call: &ToolCall) -> Result<Option<FileAction>> {
    let args: Value = serde_json::from_str(&call.function.arguments).map_err(|e| e.to_string())?;
    let s = |key: &str| args[key].as_str().map(str::to_owned).ok_or_else(|| format!("Missing {key}"));
    Ok(match call.function.name.as_str() {
        "write_file" => Some(FileAction::Write { path:s("path")?, content:s("content")? }),
        "edit_file" => Some(FileAction::Edit { path:s("path")?, old:s("old")?, new:s("new")? }),
        "run_command" => Some(FileAction::Run { program:s("program")?,
            args:serde_json::from_value(args["args"].clone()).map_err(|e| e.to_string())? }),
        _ => None,
    })
}
fn tool_result(session: &mut Session, id: &str, result: Result<String>) {
    let content = match result { Ok(s) => s, Err(e) => format!("Error: {e}") };
    session.messages.push(json!({"role":"tool","tool_call_id":id,"content":content}));
}
fn read_tool(ws: &Workspace, call: &ToolCall) -> Result<String> {
    let args: Value = serde_json::from_str(&call.function.arguments).map_err(|e| e.to_string())?;
    let field = |key: &str| args[key].as_str().ok_or_else(|| format!("Missing {key}"));
    match call.function.name.as_str() {
        "list_files" => serde_json::to_string(&ws.list(field("path")?)?).map_err(|e| e.to_string()),
        "read_file" => {
            let content = ws.read(field("path")?)?;
            let start = args["start_line"].as_u64().unwrap_or(1).max(1) as usize;
            let end = args["end_line"].as_u64().unwrap_or(u64::MAX) as usize;
            if end < start { return Err("end_line must be at least start_line".into()); }
            let mut excerpt: String = content.split_inclusive('\n').skip(start - 1).take(end - start + 1).collect();
            if excerpt.chars().count() > 12000 {
                excerpt = excerpt.chars().take(12000).collect();
                excerpt.push_str("\n[Output truncated. Request a smaller line range.]");
            }
            Ok(excerpt)
        }
        "read_skill" => ws.read_skill(field("name")?),
        _ => Err("Unknown tool".into()),
    }
}
async fn execute(ws: &Workspace, action: FileAction) -> Result<String> {
    match action {
        FileAction::Write { path, content } => { ws.write(&path, &content)?; Ok(format!("Wrote {path}")) }
        FileAction::Edit { path, old, new } => { ws.edit(&path, &old, &new)?; Ok(format!("Edited {path}")) }
        FileAction::Run { program, args } => {
            let mut cmd = tokio::process::Command::new(program);
            #[cfg(target_os = "windows")]
            cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
            cmd.args(args).current_dir(ws.root()).kill_on_drop(true);
            let output = tokio::time::timeout(Duration::from_secs(60), cmd.output()).await
                .map_err(|_| "Command timed out after 60 seconds".to_string())?.map_err(|e| e.to_string())?;
            let mut result = format!("Exit: {}\n{}\n{}", output.status, String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
            if result.len() > 32000 {
                let mut end = 32000; while !result.is_char_boundary(end) { end -= 1; }
                result.truncate(end); result.push_str("\n[output truncated]");
            }
            Ok(result)
        }
    }
}
impl Session {
    pub fn add_user(&mut self, text: String) -> Result<()> {
        if !self.pending.is_empty() { return Err("Resolve the pending action first".into()); }
        self.messages.push(json!({"role":"user","content":text}));
        Ok(())
    }
    pub fn pending_action(&self) -> Result<Option<(String, FileAction)>> {
        match self.pending.front() {
            Some(call) => Ok(action(call)?.map(|a| (call.id.clone(), a))),
            None => Ok(None),
        }
    }
    pub async fn resolve(&mut self, ws: &Workspace, id: &str, approve: bool) -> Result<()> {
        let call = self.pending.front().ok_or("No pending action")?;
        if call.id != id { return Err("Action is no longer pending".into()); }
        let call = self.pending.pop_front().unwrap();
        let result = if approve {
            match action(&call)? { Some(a) => execute(ws, a).await, None => read_tool(ws, &call) }
        } else { Err("User declined this action".into()) };
        tool_result(self, &call.id, result);
        Ok(())
    }
    pub fn cancel_pending(&mut self) {
        while let Some(call) = self.pending.pop_front() {
            tool_result(self, &call.id, Err("Cancelled".into()));
        }
    }
    pub async fn run(&mut self, ws: &Workspace, config: &ModelConfig, cancelled: &AtomicBool,
                     notify: &(dyn Fn(&str) + Send + Sync)) -> Result<Outcome> {
        if config.model.trim().is_empty() || config.base_url.trim().is_empty() ||
            (config.provider != Provider::Ollama && config.api_key.trim().is_empty()) {
            return Err("Set the provider URL and model in settings. Cloud providers also require an API key.".into());
        }
        let timeout = if config.provider == Provider::Ollama { 600 } else { 180 };
        let client = reqwest::Client::builder().timeout(Duration::from_secs(timeout)).build().map_err(|e| e.to_string())?;
        for _ in 0..32 {
            if cancelled.load(Ordering::Relaxed) { self.cancel_pending(); return Ok(Outcome::Cancelled); }
            while let Some(call) = self.pending.front() {
                match action(call) {
                    Ok(Some(action)) => return Ok(Outcome::Approval { id:call.id.clone(), action }),
                    _ => {
                        let call = self.pending.pop_front().unwrap();
                        notify(&format!("Using {}", call.function.name));
                        let result = read_tool(ws, &call);
                        tool_result(self, &call.id, result);
                    }
                }
            }
            notify("Thinking");
            let instructions = ws.read("AGENTS.md").unwrap_or_default();
            let system = format!("You are Something Potentially Absolute, a coding agent working in the selected workspace. Use tools to inspect files and make requested changes. File writes and commands require user approval. Project skills available: {}. Read relevant skills with read_skill. Explain results concisely.\n\nWorkspace instructions:\n{}", ws.skills().join(", "), instructions.chars().take(24000).collect::<String>());
            let mut messages = vec![json!({"role":"system","content":system})];
            messages.extend(self.messages.clone());
            let payload = if config.provider == Provider::Ollama {
                ollama::chat_payload(&config.model, &messages, tools(), config.context_size)?
            } else {
                json!({"model":config.model,"messages":messages,"tools":tools()})
            };
            let body = tokio::select! {
                result = request_model(&client, config, &payload, notify) => result?,
                _ = async { while !cancelled.load(Ordering::Relaxed) { tokio::time::sleep(Duration::from_millis(100)).await; } } => {
                    self.cancel_pending(); return Ok(Outcome::Cancelled);
                }
            };
            let body = if config.provider == Provider::Ollama {
                ollama::normalize_response(body, self.messages.len())?
            } else { body };
            let msg = &body["choices"][0]["message"];
            if msg.is_null() { return Err("Model response has no message".into()); }
            let calls: Vec<ToolCall> = if msg["tool_calls"].is_null() { Vec::new() } else {
                serde_json::from_value(msg["tool_calls"].clone()).map_err(|e| e.to_string())?
            };
            let mut saved = json!({"role":"assistant","content":msg["content"]});
            if !calls.is_empty() { saved["tool_calls"] = msg["tool_calls"].clone(); }
            self.messages.push(saved);
            if calls.is_empty() { return Ok(Outcome::Done); }
            self.pending = calls.into();
        }
        self.cancel_pending();
        Err("Reached the 32-step limit. Send another message to continue.".into())
    }
}
