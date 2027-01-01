use spa_agent_core::{agent::{ApprovalMode, ModelConfig, Outcome, Session}, workspace::{FileAction, Workspace}};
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
    let outcome = session.run(&ws, &config, &AtomicBool::new(false), &|_| {}, &|_| {}).await;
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
    let outcome = session.run(&ws, &config, &cancelled, &|_| {}, &|_| {}).await.unwrap();
    let id = match outcome { Outcome::Approval {id, ..} => id, _ => panic!("Expected approval") };
    assert!(!root.join("hello.txt").exists());
    session.resolve(&ws, &id, true).await.unwrap();
    assert_eq!(std::fs::read_to_string(root.join("hello.txt")).unwrap(), "hello");
    assert!(matches!(session.run(&ws, &config, &cancelled, &|_| {}, &|_| {}).await.unwrap(), Outcome::Done));
    server.join().unwrap();
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn delete_file_waits_for_approval_then_continues() {
    use spa_agent_core::workspace::FileAction;
    let root = std::env::temp_dir().join(format!("spa-delete-test-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("doomed.txt"), "doomed").unwrap();
    let ws = Workspace::open(&root).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let server = thread::spawn(move || {
        for response in [
            json!({"choices":[{"message":{"role":"assistant","content":null,"tool_calls":[
                {"id":"call-1","type":"function","function":{"name":"delete_file",
                    "arguments":json!({"path":"doomed.txt"}).to_string()}}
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
    session.add_user("Delete doomed.txt".into()).unwrap();
    let cancelled = AtomicBool::new(false);
    let outcome = session.run(&ws, &config, &cancelled, &|_| {}, &|_| {}).await.unwrap();
    let id = match outcome {
        Outcome::Approval { id, action } => { assert!(matches!(action, FileAction::Delete { .. })); id }
        _ => panic!("Expected approval"),
    };
    assert!(root.join("doomed.txt").exists(), "delete must wait for approval");
    session.resolve(&ws, &id, true).await.unwrap();
    assert!(!root.join("doomed.txt").exists(), "approved delete removes the file");
    assert!(matches!(session.run(&ws, &config, &cancelled, &|_| {}, &|_| {}).await.unwrap(), Outcome::Done));
    server.join().unwrap();
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn batch_delete_is_one_approval_and_trashes_everything() {
    use spa_agent_core::workspace::FileAction;
    let root = std::env::temp_dir().join(format!("spa-batch-delete-test-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("old-one.html"), "one").unwrap();
    std::fs::write(root.join("old-two.html"), "two").unwrap();
    let ws = Workspace::open(&root).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let server = thread::spawn(move || {
        for response in [
            json!({"choices":[{"message":{"role":"assistant","content":null,"tool_calls":[
                {"id":"call-1","type":"function","function":{"name":"delete_file",
                    "arguments":json!({"paths":["old-one.html","old-two.html"]}).to_string()}}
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
    session.add_user("delete the old files old-one.html and old-two.html".into()).unwrap();
    let cancelled = AtomicBool::new(false);
    let outcome = session.run(&ws, &config, &cancelled, &|_| {}, &|_| {}).await.unwrap();
    let id = match outcome {
        Outcome::Approval { id, action } => match action {
            FileAction::Delete { paths } => { assert_eq!(paths, vec!["old-one.html".to_string(), "old-two.html".to_string()]); id }
            other => panic!("Expected batch delete, got {other:?}"),
        },
        _ => panic!("Expected approval"),
    };
    assert!(root.join("old-one.html").exists() && root.join("old-two.html").exists(), "batch delete must wait for approval");
    session.resolve(&ws, &id, true).await.unwrap();
    assert!(!root.join("old-one.html").exists() && !root.join("old-two.html").exists(), "one approval trashes every file in the batch");
    assert!(matches!(session.run(&ws, &config, &cancelled, &|_| {}, &|_| {}).await.unwrap(), Outcome::Done));
    server.join().unwrap();
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn delete_approval_selection_trashes_only_the_ticked_files() {
    use spa_agent_core::workspace::FileAction;
    let root = std::env::temp_dir().join(format!("spa-sel-delete-test-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("keep-me.txt"), "keep").unwrap();
    std::fs::write(root.join("trash-me.txt"), "trash").unwrap();
    let ws = Workspace::open(&root).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let server = thread::spawn(move || {
        for response in [
            json!({"choices":[{"message":{"role":"assistant","content":null,"tool_calls":[
                {"id":"call-1","type":"function","function":{"name":"delete_file",
                    "arguments":json!({"paths":["keep-me.txt","trash-me.txt"]}).to_string()}}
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
    session.add_user("delete keep-me.txt and trash-me.txt".into()).unwrap();
    let cancelled = AtomicBool::new(false);
    let outcome = session.run(&ws, &config, &cancelled, &|_| {}, &|_| {}).await.unwrap();
    let id = match outcome {
        Outcome::Approval { id, action } => { assert!(matches!(action, FileAction::Delete { .. })); id }
        _ => panic!("Expected approval"),
    };
    session.resolve_with_selection(&ws, &id, true, Some(vec!["trash-me.txt".into()]), &Default::default()).await.unwrap();
    assert!(!root.join("trash-me.txt").exists(), "the ticked file is moved to the Recycle Bin");
    assert!(root.join("keep-me.txt").exists(), "an un-ticked file is left alone");
    assert!(matches!(session.run(&ws, &config, &cancelled, &|_| {}, &|_| {}).await.unwrap(), Outcome::Done));
    server.join().unwrap();
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn auto_mode_executes_file_actions_without_approval() {
    let root = std::env::temp_dir().join(format!("spa-auto-test-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("auto-gone.txt"), "gone").unwrap();
    let ws = Workspace::open(&root).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let server = thread::spawn(move || {
        for response in [
            json!({"choices":[{"message":{"role":"assistant","content":null,"tool_calls":[
                {"id":"call-1","type":"function","function":{"name":"delete_file",
                    "arguments":json!({"paths":["auto-gone.txt"]}).to_string()}}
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
    let config = ModelConfig { base_url:format!("http://{address}"), model:"test".into(), api_key:"test".into(),
        approval_mode: ApprovalMode::Auto, ..Default::default() };
    let mut session = Session::default();
    session.add_user("delete auto-gone.txt".into()).unwrap();
    let cancelled = AtomicBool::new(false);
    let outcome = session.run(&ws, &config, &cancelled, &|_| {}, &|_| {}).await.unwrap();
    assert!(matches!(outcome, Outcome::Done), "Auto mode must not pause for file actions");
    assert!(!root.join("auto-gone.txt").exists(), "Auto mode executes the delete without approval");
    server.join().unwrap();
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn always_allow_kind_skips_approval_for_the_rest_of_the_chat() {
    let root = std::env::temp_dir().join(format!("spa-always-test-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("gone.txt"), "gone").unwrap();
    let ws = Workspace::open(&root).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let server = thread::spawn(move || {
        for response in [
            json!({"choices":[{"message":{"role":"assistant","content":null,"tool_calls":[
                {"id":"call-1","type":"function","function":{"name":"delete_file",
                    "arguments":json!({"paths":["gone.txt"]}).to_string()}}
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
    assert!(session.allow_kind("delete"));
    session.add_user("delete gone.txt".into()).unwrap();
    let cancelled = AtomicBool::new(false);
    let outcome = session.run(&ws, &config, &cancelled, &|_| {}, &|_| {}).await.unwrap();
    assert!(matches!(outcome, Outcome::Done), "always-allowed kind must not pause");
    assert!(!root.join("gone.txt").exists(), "always-allowed delete executes without approval");
    server.join().unwrap();
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn deny_rule_blocks_even_in_turbo() {
    let root = std::env::temp_dir().join(format!("spa-deny-test-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("keep.env"), "secret").unwrap();
    let ws = Workspace::open(&root).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let server = thread::spawn(move || {
        for response in [
            json!({"choices":[{"message":{"role":"assistant","content":null,"tool_calls":[
                {"id":"call-1","type":"function","function":{"name":"delete_file",
                    "arguments":json!({"paths":["keep.env"]}).to_string()}}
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
    let config = ModelConfig { base_url:format!("http://{address}"), model:"test".into(), api_key:"test".into(),
        approval_mode: ApprovalMode::Turbo, rules: "deny delete_file(*.env)".into(), ..Default::default() };
    let mut session = Session::default();
    session.add_user("delete keep.env".into()).unwrap();
    let cancelled = AtomicBool::new(false);
    let outcome = session.run(&ws, &config, &cancelled, &|_| {}, &|_| {}).await.unwrap();
    assert!(matches!(outcome, Outcome::Done));
    assert!(root.join("keep.env").exists(), "deny rule must block the delete even in Turbo");
    assert!(session.messages.iter().any(|m| m["content"].as_str().unwrap_or("").contains("Blocked by a deny rule")), "agent is told why it was blocked");
    server.join().unwrap();
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn plan_mode_writes_plan_md_blocks_everything_else() {
    let root = std::env::temp_dir().join(format!("spa-plan-test-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("other.txt"), "keep").unwrap();
    let ws = Workspace::open(&root).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let server = thread::spawn(move || {
        for response in [
            json!({"choices":[{"message":{"role":"assistant","content":null,"tool_calls":[
                {"id":"call-1","type":"function","function":{"name":"write_file",
                    "arguments":json!({"path":"other.txt","content":"overwritten"}).to_string()}}
            ]}}]}),
            json!({"choices":[{"message":{"role":"assistant","content":null,"tool_calls":[
                {"id":"call-2","type":"function","function":{"name":"write_file",
                    "arguments":json!({"path":"PLAN.md","content":"1. step one"}).to_string()}}
            ]}}]}),
            json!({"choices":[{"message":{"role":"assistant","content":"Plan written to PLAN.md."}}]}),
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
    let config = ModelConfig { base_url:format!("http://{address}"), model:"test".into(), api_key:"test".into(),
        plan_mode: true, ..Default::default() };
    let mut session = Session::default();
    session.add_user("update the project".into()).unwrap();
    let cancelled = AtomicBool::new(false);
    let outcome = session.run(&ws, &config, &cancelled, &|_| {}, &|_| {}).await.unwrap();
    assert!(matches!(outcome, Outcome::Done), "plan mode never pauses for approval");
    assert_eq!(std::fs::read_to_string(root.join("other.txt")).unwrap(), "keep", "plan mode blocks writing project files");
    assert_eq!(std::fs::read_to_string(root.join("PLAN.md")).unwrap(), "1. step one", "plan mode writes PLAN.md");
    server.join().unwrap();
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn streams_text_and_thinking_deltas() {
    use spa_agent_core::agent::StreamDelta;
    let root = std::env::temp_dir().join(format!("spa-stream-test-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let ws = Workspace::open(&root).unwrap();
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
                assert!(headers.starts_with("POST /chat/completions "));
                let len = headers.lines().find_map(|l| l.to_lowercase().strip_prefix("content-length:")
                    .and_then(|v| v.trim().parse::<usize>().ok())).unwrap();
                if bytes.len() >= end + 4 + len { break; }
            }
        }
        let body = concat!(
            "data: {\"choices\":[{\"delta\":{\"reasoning_content\":\"Let me think.\"}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"content\":\"Wor\"}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"content\":\"ld\"}}]}\n\n",
            "data: [DONE]\n\n",
        );
        write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
    });
    let config = ModelConfig { base_url:format!("http://{address}"), model:"test".into(), api_key:"test".into(), ..Default::default() };
    let mut session = Session::default();
    session.add_user("Hello".into()).unwrap();
    let deltas = std::sync::Mutex::new(Vec::new());
    let delta = |d: StreamDelta| deltas.lock().unwrap().push(d);
    let outcome = session.run(&ws, &config, &AtomicBool::new(false), &|_| {}, &delta).await;
    assert!(matches!(outcome, Ok(Outcome::Done)));
    let deltas = deltas.into_inner().unwrap();
    assert_eq!(deltas[..3], vec![
        StreamDelta::Thinking("Let me think.".to_string()),
        StreamDelta::Text("Wor".to_string()),
        StreamDelta::Text("ld".to_string()),
    ]);
    assert_eq!(deltas.len(), 4, "a final Stats delta is emitted");
    match &deltas[3] {
        StreamDelta::Stats { tokens, tokens_per_second } => {
            assert_eq!(*tokens, 4, "estimated from streamed characters");
            assert!(*tokens_per_second > 0.0);
        }
        other => panic!("expected Stats, got {other:?}"),
    }
    let saved = session.messages.iter().find(|m| m["role"] == "assistant").unwrap();
    assert_eq!(saved["content"], "World");
    assert_eq!(saved["reasoning_content"], "Let me think.");
    server.join().unwrap();
    std::fs::remove_dir_all(root).unwrap();
}
#[tokio::test]
async fn compacts_long_transcript_when_near_context_limit() {
    use std::sync::{Arc, Mutex};
    let root = std::env::temp_dir().join(format!("spa-compact-test-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("PLAN.md"), "# Plan\nPLAN_MARKER_COMPACT_TEST step one").unwrap();
    let ws = Workspace::open(&root).unwrap();
    let captured: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let captured_for_server = Arc::clone(&captured);
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let server = thread::spawn(move || {
        // 1) the compaction summarizer call; 2) the real (compacted) turn request.
        for body in [
            r#"{"choices":[{"message":{"role":"assistant","content":"COMPACTION_MARKER_SUMMARY: fixing the parser per the plan"}}]}"#,
            r#"{"choices":[{"message":{"role":"assistant","content":"Done after compaction"}}]}"#,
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
                    if bytes.len() >= end + 4 + len {
                        captured_for_server.lock().unwrap().push(String::from_utf8_lossy(&bytes[end + 4..end + 4 + len]).into_owned());
                        break;
                    }
                }
            }
            write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
        }
    });
    let config = ModelConfig { base_url:format!("http://{address}"), model:"test".into(), api_key:"test".into(), context_size: 8192, ..Default::default() };
    let mut session = Session::default();
    for i in 0..10 {
        session.messages.push(json!({"role":"user","content": format!("FILLER_MESSAGE_{i:02} {}", "x".repeat(3000))}));
        session.messages.push(json!({"role":"assistant","content": format!("FILLER_REPLY_{i:02} {}", "y".repeat(3000))}));
    }
    session.add_user("What did we decide about the parser?".into()).unwrap();
    let outcome = session.run(&ws, &config, &AtomicBool::new(false), &|_| {}, &|_| {}).await.unwrap();
    assert!(matches!(outcome, Outcome::Done));
    server.join().unwrap();
    let captured = captured.lock().unwrap();
    assert_eq!(captured.len(), 2, "expected a compaction request followed by the turn request");
    assert!(captured[0].contains("FILLER_MESSAGE_00"), "summarizer must see the oldest turns");
    assert!(!captured[1].contains("FILLER_MESSAGE_00"), "compacted turn request must not carry dropped content");
    assert!(captured[1].contains("COMPACTION_MARKER_SUMMARY"), "compacted turn request must carry the summary");
    assert!(captured[1].contains("PLAN_MARKER_COMPACT_TEST"), "PLAN.md must be kept verbatim in the compacted context");
    assert_eq!(session.messages[0]["role"].as_str(), Some("user"));
    assert!(session.messages[0]["content"].as_str().unwrap().contains("COMPACTION_MARKER_SUMMARY"));
    assert!(session.messages[0]["content"].as_str().unwrap().contains("PLAN_MARKER_COMPACT_TEST"));
    std::fs::remove_dir_all(root).unwrap();
}
#[tokio::test]
async fn download_waits_for_approval_and_writes_nothing() {
    let root = std::env::temp_dir().join(format!("spa-download-test-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let ws = Workspace::open(&root).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let server = thread::spawn(move || {
        let body = json!({"choices":[{"message":{"role":"assistant","content":null,"tool_calls":[
            {"id":"call-1","type":"function","function":{"name":"download_file",
                "arguments":json!({"url":"https://example.com/logo.png","path":"assets/logo.png"}).to_string()}}
        ]}}]});
        let body = serde_json::to_string::<Value>(&body).unwrap();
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
        write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
    });
    let config = ModelConfig { base_url:format!("http://{address}"), model:"test".into(), api_key:"test".into(), ..Default::default() };
    let mut session = Session::default();
    session.add_user("get the logo".into()).unwrap();
    let outcome = session.run(&ws, &config, &AtomicBool::new(false), &|_| {}, &|_| {}).await.unwrap();
    server.join().unwrap();
    match outcome {
        Outcome::Approval { action: FileAction::Download { url, path }, .. } => {
            assert_eq!(url, "https://example.com/logo.png");
            assert_eq!(path, "assets/logo.png");
        }
        _ => panic!("expected a download approval"),
    }
    assert!(!root.join("assets/logo.png").exists(), "unapproved download must not write anything");
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn download_blocked_by_deny_rule_in_turbo() {
    let root = std::env::temp_dir().join(format!("spa-download-deny-test-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let ws = Workspace::open(&root).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let server = thread::spawn(move || {
        for response in [
            json!({"choices":[{"message":{"role":"assistant","content":null,"tool_calls":[
                {"id":"call-1","type":"function","function":{"name":"download_file",
                    "arguments":json!({"url":"https://example.com/tool.exe","path":"assets/tool.exe"}).to_string()}}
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
                    let len = headers.lines().find_map(|l| l.to_lowercase().strip_prefix("content-length:").and_then(|v| v.trim().parse::<usize>().ok())).unwrap();
                    if bytes.len() >= end + 4 + len { break; }
                }
            }
            let body = serde_json::to_string::<Value>(&response).unwrap();
            write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
        }
    });
    let config = ModelConfig { base_url:format!("http://{address}"), model:"test".into(), api_key:"test".into(),
        approval_mode: ApprovalMode::Turbo, rules: "deny download_file(*.exe)".into(), ..Default::default() };
    let mut session = Session::default();
    session.add_user("download the installer".into()).unwrap();
    let outcome = session.run(&ws, &config, &AtomicBool::new(false), &|_| {}, &|_| {}).await.unwrap();
    assert!(matches!(outcome, Outcome::Done));
    assert!(!root.join("assets/tool.exe").exists(), "deny rule must block the download even in Turbo");
    assert!(session.messages.iter().any(|m| m["content"].as_str().unwrap_or("").contains("Blocked by a deny rule")));
    server.join().unwrap();
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn fetch_url_to_private_host_is_refused_by_the_agent() {
    let root = std::env::temp_dir().join(format!("spa-fetch-guard-test-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let ws = Workspace::open(&root).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let server = thread::spawn(move || {
        for response in [
            json!({"choices":[{"message":{"role":"assistant","content":null,"tool_calls":[
                {"id":"call-1","type":"function","function":{"name":"fetch_url",
                    "arguments":json!({"url":"http://127.0.0.1:1/internal"}).to_string()}}
            ]}}]}),
            json!({"choices":[{"message":{"role":"assistant","content":"I could not fetch that"}}]}),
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
            let body = serde_json::to_string::<Value>(&response).unwrap();
            write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
        }
    });
    let config = ModelConfig { base_url:format!("http://{address}"), model:"test".into(), api_key:"test".into(), ..Default::default() };
    let mut session = Session::default();
    session.add_user("fetch that internal page".into()).unwrap();
    let outcome = session.run(&ws, &config, &AtomicBool::new(false), &|_| {}, &|_| {}).await.unwrap();
    assert!(matches!(outcome, Outcome::Done));
    let tool_error = session.messages.iter().find(|m| m["role"].as_str() == Some("tool")).unwrap();
    assert!(tool_error["content"].as_str().unwrap_or("").contains("private host"), "the agent must see the refusal reason");
    server.join().unwrap();
    std::fs::remove_dir_all(root).unwrap();
}
