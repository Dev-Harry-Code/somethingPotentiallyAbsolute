use spa_agent_core::{agent::{ModelConfig, Outcome, Session}, workspace::Workspace};
use std::{io::{Read, Write}, net::TcpListener, sync::atomic::AtomicBool, thread};
use serde_json::{json, Value};

#[tokio::test]
async fn retries_temporary_service_unavailability() {
    let root = std::env::temp_dir().join(format!("spa-retry-test-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let ws = Workspace::open(&root).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let server = thread::spawn(move || {
        for (status, body) in [
            ("503 Service Unavailable", r#"{"error":{"message":"Temporarily unavailable"}}"#),
            ("200 OK", r#"{"choices":[{"message":{"role":"assistant","content":"Recovered"}}]}"#),
        ] {
            let (mut stream, _) = listener.accept().unwrap();
            let mut bytes = Vec::new();
            let mut buffer = [0; 4096];
            loop {
                let n = stream.read(&mut buffer).unwrap();
                assert!(n > 0);
                bytes.extend_from_slice(&buffer[..n]);
                if let Some(end) = bytes.windows(4).position(|w| w == b"\r\n\r\n") {
                    let headers = String::from_utf8_lossy(&bytes[..end]);
                    let len = headers.lines().find_map(|l| l.to_lowercase().strip_prefix("content-length:").and_then(|v| v.trim().parse::<usize>().ok())).unwrap();
                    if bytes.len() >= end + 4 + len { break; }
                }
            }
            write!(stream, "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
        }
    });
    let config = ModelConfig { base_url:format!("http://{address}"), model:"test".into(), api_key:"test".into(), ..Default::default() };
    let mut session = Session::default();
    session.add_user("Hello".into()).unwrap();
    let outcome = session.run(&ws, &config, &AtomicBool::new(false), &|_| {}).await;
    assert!(matches!(outcome, Ok(Outcome::Done)));
    server.join().unwrap();
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn write_waits_for_approval_then_continues() {
    let root = std::env::temp_dir().join(format!("spa-agent-test-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let ws = Workspace::open(&root).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let server = thread::spawn(move || {
        for response in [
            json!({"choices":[{"message":{"role":"assistant","content":null,"tool_calls":[
                {"id":"call-1","type":"function","function":{"name":"write_file",
                    "arguments":json!({"path":"hello.txt","content":"hello"}).to_string()}}
            ]}}]}),
            json!({"choices":[{"message":{"role":"assistant","content":"Done"}}]}),
        ] {
            let (mut stream, _) = listener.accept().unwrap();
            let mut bytes = Vec::new();
            let mut buffer = [0; 4096];
            loop {
                let n = stream.read(&mut buffer).unwrap();
                assert!(n > 0);
                bytes.extend_from_slice(&buffer[..n]);
                if let Some(end) = bytes.windows(4).position(|w| w == b"\r\n\r\n") {
                    let headers = String::from_utf8_lossy(&bytes[..end]);
                    assert!(headers.starts_with("POST /chat/completions"));
                    let len = headers.lines().find_map(|l| l.to_lowercase().strip_prefix("content-length:").and_then(|v| v.trim().parse::<usize>().ok())).unwrap();
                    if bytes.len() >= end + 4 + len { break; }
                }
            }
            let body = serde_json::to_string::<Value>(&response).unwrap();
            write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body).unwrap();
        }
    });
    let config = ModelConfig { base_url:format!("http://{address}"), model:"test".into(), api_key:"test".into(), ..Default::default() };
    let mut session = Session::default();
    session.add_user("Write hello".into()).unwrap();
    let cancelled = AtomicBool::new(false);
    let outcome = session.run(&ws, &config, &cancelled, &|_| {}).await.unwrap();
    let id = match outcome { Outcome::Approval {id, ..} => id, _ => panic!("Expected approval") };
    assert!(!root.join("hello.txt").exists());
    session.resolve(&ws, &id, true).await.unwrap();
    assert_eq!(std::fs::read_to_string(root.join("hello.txt")).unwrap(), "hello");
    assert!(matches!(session.run(&ws, &config, &cancelled, &|_| {}).await.unwrap(), Outcome::Done));
    server.join().unwrap();
    std::fs::remove_dir_all(root).unwrap();
}
