#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use spa_agent_core::{agent::{ModelConfig, Outcome, Provider, Session, StreamDelta}, ollama, workspace::Workspace};
use std::{collections::HashSet, fs, path::PathBuf, sync::{atomic::{AtomicBool, Ordering}, Mutex as StdMutex}, time::{Duration, SystemTime, UNIX_EPOCH}};
use tauri::{AppHandle, Emitter, Manager, State};
use tokio::sync::Mutex;

#[derive(Clone, Serialize, Deserialize)]
struct Record { id: String, title: String, workspace: String, updated: u64, session: Session }
#[derive(Default)]
struct Store { current: Option<Record> }
#[derive(Default)]
struct AppState {
    store: Mutex<Store>,
    cancelled: AtomicBool,
    exiting: AtomicBool,
    local_models: StdMutex<HashSet<(String, String)>>,
}

fn track_model(state: &AppState, config: &ModelConfig, status: &str) {
    if status != "Thinking" || config.provider != Provider::Ollama { return; }
    let mut models = state.local_models.lock().unwrap_or_else(|e| e.into_inner());
    if !state.exiting.load(Ordering::SeqCst) {
        models.insert((config.base_url.clone(), config.model.clone()));
    }
}

fn begin_request(state: &AppState) -> Result<(), String> {
    state.cancelled.store(false, Ordering::SeqCst);
    if state.exiting.load(Ordering::SeqCst) {
        state.cancelled.store(true, Ordering::SeqCst);
        return Err("Application is closing".into());
    }
    Ok(())
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Settings {
    base_url: String, model: String, api_key: String,
    #[serde(default)] provider: String,
    #[serde(default = "default_context")] context_size: u32,
    #[serde(default)] permission_mode: String,
    #[serde(default)] rules: String,
    #[serde(default)] plan_mode: bool,
}
fn default_context() -> u32 { 8192 }
impl Settings {
    fn config(self) -> Result<ModelConfig, String> {
        let approval_mode = match self.permission_mode.as_str() {
            "auto" => spa_agent_core::agent::ApprovalMode::Auto,
            "turbo" => spa_agent_core::agent::ApprovalMode::Turbo,
            _ => spa_agent_core::agent::ApprovalMode::RequestReview,
        };
        let rules = self.rules.clone();
        let plan_mode = self.plan_mode;
        let provider = match self.provider.as_str() {
            "ollama" => Provider::Ollama,
            "" | "cloud" => Provider::OpenAiCompatible,
            _ => return Err("Unknown model provider".into()),
        };
        if self.model.trim().is_empty() || self.base_url.trim().is_empty() {
            return Err("Set the model and URL in settings first.".into());
        }
        Ok(ModelConfig { base_url:self.base_url, model:self.model, api_key:self.api_key,
            provider, context_size:self.context_size, approval_mode, rules, plan_mode })
    }
}
fn now() -> u64 { SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64 }
fn folder(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app.path().app_data_dir().map_err(|e| e.to_string())?.join("sessions");
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}
fn save(app: &AppHandle, record: &Record) -> Result<(), String> {
    let data = serde_json::to_vec_pretty(record).map_err(|e| e.to_string())?;
    fs::write(folder(app)?.join(format!("{}.json", record.id)), data).map_err(|e| e.to_string())
}
fn view(record: &Record, outcome: Option<Outcome>, error: Option<String>, plan_ready: bool) -> Value {
    let messages: Vec<Value> = record.session.messages.iter().filter_map(|m| {
        let role = m["role"].as_str()?;
        let content = m["content"].as_str().unwrap_or("");
        let reasoning = m["reasoning_content"].as_str().unwrap_or("");
        if content.is_empty() && reasoning.is_empty() { return None; }
        Some(json!({"role":role,"content":content,"reasoningContent":reasoning}))
    }).collect();
    let approval = outcome.or_else(|| record.session.pending_action().ok().flatten()
        .map(|(id,action)| Outcome::Approval { id, action }));
    // For a proposed write to a path that does not exist, look for a near-copy of an existing
    // file (app.ts vs app-v2.ts) so the UI can warn that the agent should edit in place.
    let similar = match &approval {
        Some(Outcome::Approval { action: spa_agent_core::workspace::FileAction::Write { path, .. }, .. })
            if !std::path::Path::new(&record.workspace).join(path).exists() =>
        {
            Workspace::open(std::path::Path::new(&record.workspace)).ok().and_then(|ws| ws.similar_file(path))
        }
        _ => None,
    };
    let files = match &approval {
        Some(Outcome::Approval { action: spa_agent_core::workspace::FileAction::Delete { .. }, .. }) =>
            Workspace::open(std::path::Path::new(&record.workspace)).ok().map(|ws| ws.tree(300)),
        _ => None,
    };
    let mut approval = serde_json::to_value(&approval).ok();
    if let Some(value) = &mut approval {
        if let Some(found) = similar {
            value["action"]["similar"] = json!(found);
        }
        if let Some(list) = files {
            value["action"]["files_in_workspace"] = json!(list);
        }
    }
    json!({"id":record.id,"title":record.title,"workspace":record.workspace,"messages":messages,
        "outcome":approval,"error":error,"planReady":plan_ready})
}
fn display_path(path: &std::path::Path) -> String {
    let s = path.to_string_lossy().into_owned();
    if let Some(rest) = s.strip_prefix(r"\\?\UNC\") { format!(r"\\{rest}") }
    else { s.strip_prefix(r"\\?\").unwrap_or(&s).to_string() }
}
#[tauri::command]
async fn pick_folder(window: tauri::WebviewWindow) -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(move || rfd::FileDialog::new().set_parent(&window).pick_folder()
        .map(|p| p.to_string_lossy().into_owned())).await.map_err(|e| e.to_string())
}
#[tauri::command]
async fn pick_attachments(window: tauri::WebviewWindow) -> Result<Vec<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        rfd::FileDialog::new().set_parent(&window).pick_files().unwrap_or_default()
            .into_iter().map(|path| display_path(&path)).collect()
    }).await.map_err(|e| e.to_string())
}
#[tauri::command]
async fn new_session(app: AppHandle, state: State<'_, AppState>, workspace: String) -> Result<Value, String> {
    let ws = Workspace::open(std::path::Path::new(&workspace))?;
    let mut store = state.store.lock().await;
    let t = now();
    let record = Record { id:format!("{t}-{}", std::process::id()), title:"New session".into(),
        workspace:display_path(ws.root()), updated:t, session:Session::default() };
    save(&app, &record)?;
    let result = view(&record, None, None, false);
    store.current = Some(record);
    Ok(result)
}
#[tauri::command]
fn list_sessions(app: AppHandle) -> Result<Vec<Value>, String> {
    let mut records: Vec<Record> = fs::read_dir(folder(&app)?).map_err(|e| e.to_string())?
        .filter_map(|e| fs::read(e.ok()?.path()).ok())
        .filter_map(|b| serde_json::from_slice(&b).ok()).collect();
    records.sort_by_key(|r| std::cmp::Reverse(r.updated));
    Ok(records.iter().map(|r| json!({"id":r.id,"title":r.title,"workspace":r.workspace,"updated":r.updated})).collect())
}
fn valid_session_id(id: &str) -> bool { !id.is_empty() && id.chars().all(|c| c.is_ascii_digit() || c == '-') }
#[tauri::command]
async fn delete_session(app: AppHandle, state: State<'_, AppState>, id: String) -> Result<bool, String> {
    if !valid_session_id(&id) { return Err("Invalid session".into()); }
    let path = folder(&app)?.join(format!("{id}.json"));
    match fs::remove_file(&path) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e.to_string()),
    }
    let mut store = state.store.lock().await;
    if store.current.as_ref().is_some_and(|record| record.id == id) { store.current = None; }
    Ok(true)
}
#[tauri::command]
async fn delete_workspace_sessions(app: AppHandle, state: State<'_, AppState>, workspace: String) -> Result<usize, String> {
    let mut removed = 0usize;
    for entry in fs::read_dir(folder(&app)?).map_err(|e| e.to_string())? {
        let path = entry.map_err(|e| e.to_string())?.path();
        if path.extension().and_then(|ext| ext.to_str()) != Some("json") { continue; }
        let Ok(bytes) = fs::read(&path) else { continue };
        let Ok(record) = serde_json::from_slice::<Record>(&bytes) else { continue };
        if record.workspace != workspace { continue; }
        fs::remove_file(&path).map_err(|e| e.to_string())?;
        removed += 1;
    }
    let mut store = state.store.lock().await;
    if store.current.as_ref().is_some_and(|record| record.workspace == workspace) { store.current = None; }
    Ok(removed)
}
#[tauri::command]
async fn load_session(app: AppHandle, state: State<'_, AppState>, id: String) -> Result<Value, String> {
    if !valid_session_id(&id) { return Err("Invalid session".into()); }
    let bytes = fs::read(folder(&app)?.join(format!("{id}.json"))).map_err(|e| e.to_string())?;
    let record: Record = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    Workspace::open(std::path::Path::new(&record.workspace))?;
    let result = view(&record, None, None, false);
    state.store.lock().await.current = Some(record);
    Ok(result)
}
#[tauri::command]
async fn list_files(state: State<'_, AppState>, path: String) -> Result<Value, String> {
    let store = state.store.lock().await;
    let record = store.current.as_ref().ok_or("Open a workspace first")?;
    let ws = Workspace::open(std::path::Path::new(&record.workspace))?;
    serde_json::to_value(ws.list(&path)?).map_err(|e| e.to_string())
}
#[tauri::command]
async fn read_file(state: State<'_, AppState>, path: String) -> Result<String, String> {
    let store = state.store.lock().await;
    let record = store.current.as_ref().ok_or("Open a workspace first")?;
    Workspace::open(std::path::Path::new(&record.workspace))?.read(&path)
}
#[tauri::command]
async fn list_ollama_models(base_url: String) -> Result<Vec<ollama::LocalModel>, String> {
    ollama::list_models(&base_url).await
}
#[tauri::command]
async fn submit(app: AppHandle, state: State<'_, AppState>, text: String, settings: Settings) -> Result<Value, String> {
    if text.trim().is_empty() { return Err("Enter a message".into()); }
    let config = settings.config()?;
    let mut store = state.store.lock().await;
    let record = store.current.as_mut().ok_or("Open a workspace first")?;
    let ws = Workspace::open(std::path::Path::new(&record.workspace))?;
    record.session.add_user(text.clone())?;
    if record.title == "New session" { record.title = text.chars().take(48).collect(); }
    begin_request(&state)?;
    let notify = |s: &str| { track_model(&state, &config, s); let _ = app.emit("agent-status", s); };
    let delta = |event: StreamDelta| match event {
        StreamDelta::Text(text) => { let _ = app.emit("agent-delta", json!({"kind":"text","text":text})); }
        StreamDelta::Thinking(text) => { let _ = app.emit("agent-delta", json!({"kind":"thinking","text":text})); }
        StreamDelta::Stats { tokens, tokens_per_second } => { let _ = app.emit("agent-stats", json!({"tokens":tokens,"tokensPerSecond":tokens_per_second})); }
    };
    let result = record.session.run(&ws, &config, &state.cancelled, &notify, &delta).await;
    record.updated = now(); save(&app, record)?;
    let plan_ready = config.plan_mode && std::path::Path::new(&record.workspace).join("PLAN.md").exists();
    Ok(match result { Ok(o) => view(record, Some(o), None, plan_ready), Err(e) => view(record, None, Some(e), plan_ready) })
}
#[tauri::command]
async fn decide(app: AppHandle, state: State<'_, AppState>, id: String, approve: bool, settings: Settings, selection: Option<Vec<String>>, always_allow: Option<String>) -> Result<Value, String> {
    let config = settings.config()?;
    let mut store = state.store.lock().await;
    let record = store.current.as_mut().ok_or("Open a workspace first")?;
    let ws = Workspace::open(std::path::Path::new(&record.workspace))?;
    begin_request(&state)?;
    if let Some(kind) = always_allow.as_deref() { record.session.allow_kind(kind); }
    record.session.resolve_with_selection(&ws, &id, approve, selection, &config).await?;
    let notify = |s: &str| { track_model(&state, &config, s); let _ = app.emit("agent-status", s); };
    let delta = |event: StreamDelta| match event {
        StreamDelta::Text(text) => { let _ = app.emit("agent-delta", json!({"kind":"text","text":text})); }
        StreamDelta::Thinking(text) => { let _ = app.emit("agent-delta", json!({"kind":"thinking","text":text})); }
        StreamDelta::Stats { tokens, tokens_per_second } => { let _ = app.emit("agent-stats", json!({"tokens":tokens,"tokensPerSecond":tokens_per_second})); }
    };
    let result = record.session.run(&ws, &config, &state.cancelled, &notify, &delta).await;
    record.updated = now(); save(&app, record)?;
    let plan_ready = config.plan_mode && std::path::Path::new(&record.workspace).join("PLAN.md").exists();
    Ok(match result { Ok(o) => view(record, Some(o), None, plan_ready), Err(e) => view(record, None, Some(e), plan_ready) })
}
#[tauri::command]
fn stop(state: State<'_, AppState>) { state.cancelled.store(true, Ordering::Relaxed); }
fn main() {
    tauri::Builder::default().manage(AppState::default())
        .invoke_handler(tauri::generate_handler![pick_folder,pick_attachments,new_session,list_sessions,load_session,delete_session,delete_workspace_sessions,list_files,read_file,list_ollama_models,submit,decide,stop])
        .build(tauri::generate_context!()).expect("error building application")
        .run(|app, event| {
            if let tauri::RunEvent::ExitRequested { api, .. } = event {
                let state = app.state::<AppState>();
                if state.exiting.swap(true, Ordering::SeqCst) { return; }
                api.prevent_exit();
                state.cancelled.store(true, Ordering::SeqCst);
                let models: Vec<_> = state.local_models.lock().unwrap_or_else(|e| e.into_inner())
                    .iter().cloned().collect();
                let app = app.clone();
                tauri::async_runtime::spawn(async move {
                    // Give an in-flight request time to observe cancellation before unloading.
                    let state = app.state::<AppState>();
                    let _ = tokio::time::timeout(Duration::from_secs(1), async {
                        drop(state.store.lock().await);
                    }).await;
                    let mut tasks = tokio::task::JoinSet::new();
                    for (url, model) in models {
                        tasks.spawn(async move { let _ = ollama::unload_model(&url, &model).await; });
                    }
                    let _ = tokio::time::timeout(Duration::from_secs(5), async {
                        while tasks.join_next().await.is_some() {}
                    }).await;
                    app.exit(0);
                });
            }
        });
}
