use spa_agent_core::{agent::{ModelConfig, Outcome, Provider, Session}, workspace::Workspace};
use serde_json::{json, Value};
use std::{io::{Read, Write}, net::TcpListener, sync::atomic::AtomicBool, thread};

#[tokio::test]
async fn unload_requests_immediate_release() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut bytes = Vec::new();
        let mut buffer = [0; 4096];
        loop {
            let n = stream.read(&mut buffer).unwrap();
            assert!(n > 0);
            bytes.extend_from_slice(&buffer[..n]);
            if let Some(end) = bytes.windows(4).position(|w| w == b"\r\n\r\n") {
                let headers = String::from_utf8_lossy(&bytes[..end]);
                assert!(headers.starts_with("POST /api/generate "));
                let length = headers.lines().find_map(|line| line.to_lowercase()
                    .strip_prefix("content-length:").and_then(|v| v.trim().parse::<usize>().ok())).unwrap();
                if bytes.len() >= end + 4 + length {
                    let body: Value = serde_json::from_slice(&bytes[end+4..end+4+length]).unwrap();
                    assert_eq!(body["model"], "example:8b");
                    assert_eq!(body["keep_alive"], 0);
                    break;
                }
            }
        }
        write!(stream, "HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}",
            "{}").unwrap();
    });
    spa_agent_core::ollama::unload_model(&format!("http://{address}/"), "example:8b").await.unwrap();
    server.join().unwrap();
}

#[tokio::test]
async fn native_ollama_tools_work_without_a_key() {
    let root = std::env::temp_dir().join(format!("spa-ollama-test-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let ws = Workspace::open(&root).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let server = thread::spawn(move || {
        for turn in 0..2 {
            let (mut stream, _) = listener.accept().unwrap();
            let mut bytes = Vec::new();
            let mut buf = [0; 4096];
            let payload = loop {
                let n = stream.read(&mut buf).unwrap();
                assert!(n > 0);
                bytes.extend_from_slice(&buf[..n]);
                if let Some(end) = bytes.windows(4).position(|w| w == b"\r\n\r\n") {
                    let headers = String::from_utf8_lossy(&bytes[..end]);
                    assert!(headers.starts_with("POST /api/chat "));
                    assert!(!headers.to_lowercase().contains("authorization:"));
                    let len = headers.lines().find_map(|l| l.to_lowercase().strip_prefix("content-length:")
                        .and_then(|v| v.trim().parse::<usize>().ok())).unwrap();
                    if bytes.len() >= end + 4 + len {
                        break serde_json::from_slice::<Value>(&bytes[end+4..end+4+len]).unwrap();
                    }
                }
            };
            assert_eq!(payload["options"]["num_ctx"], 8192);
            assert_eq!(payload["stream"], true);
            assert_eq!(payload["think"], true);
            let body = if turn == 0 {
                json!({"message":{"role":"assistant","content":"","tool_calls":[
                    {"function":{"name":"write_file","arguments":{"path":"hello.txt","content":"hello"}}}
                ]}})
            } else {
                let messages = payload["messages"].as_array().unwrap();
                assert_eq!(messages.last().unwrap()["tool_name"], "write_file");
                assert_eq!(messages.last().unwrap()["role"], "tool");
                assert_eq!(messages[messages.len()-2]["tool_calls"][0]["function"]["arguments"]["path"], "hello.txt");
                json!({"message":{"role":"assistant","content":"Done"}})
            }.to_string();
            write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
        }
    });
    let config = ModelConfig { provider:Provider::Ollama, base_url:format!("http://{address}"),
        model:"qwen3:8b".into(), context_size:8192, ..Default::default() };
    let mut session = Session::default();
    session.add_user("Write hello".into()).unwrap();
    let cancelled = AtomicBool::new(false);
    let id = match session.run(&ws, &config, &cancelled, &|_| {}, &|_| {}).await.unwrap() {
        Outcome::Approval { id, .. } => id, _ => panic!("Expected approval"),
    };
    session.resolve(&ws, &id, true).await.unwrap();
    assert!(matches!(session.run(&ws, &config, &cancelled, &|_| {}, &|_| {}).await.unwrap(), Outcome::Done));
    assert_eq!(std::fs::read_to_string(root.join("hello.txt")).unwrap(), "hello");
    server.join().unwrap();
    std::fs::remove_dir_all(root).unwrap();
}
