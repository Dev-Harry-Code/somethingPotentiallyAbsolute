use spa_agent_core::workspace::{Workspace, FileAction};
use std::{fs, time::{SystemTime, UNIX_EPOCH}};

fn fixture() -> (std::path::PathBuf, Workspace) {
    let root = std::env::temp_dir().join(format!("spa-test-{}-{}", std::process::id(), SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()));
    fs::create_dir_all(&root).unwrap();
    let ws = Workspace::open(&root).unwrap();
    (root, ws)
}

#[test]
fn writes_reads_and_edits() {
    let (root, ws) = fixture();
    ws.write("src/main.rs", "hello world").unwrap();
    assert_eq!(ws.read("src/main.rs").unwrap(), "hello world");
    ws.edit("src/main.rs", "world", "Rust").unwrap();
    assert_eq!(ws.read("src/main.rs").unwrap(), "hello Rust");
    assert!(ws.edit("src/main.rs", "missing", "x").is_err());
    assert!(ws.list("").unwrap().iter().any(|e| e.name == "src"));
    assert!(FileAction::Write { path: "x".into(), content: "y".into() }.needs_approval());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn rejects_paths_outside_workspace() {
    let (root, ws) = fixture();
    assert!(ws.read("../outside").is_err());
    assert!(ws.write("../outside", "x").is_err());
    fs::remove_dir_all(root).unwrap();
}
