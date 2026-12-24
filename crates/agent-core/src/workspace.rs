use serde::{Deserialize, Serialize};
use std::{fs, path::{Component, Path, PathBuf}};

pub type Result<T> = std::result::Result<T, String>;
const MAX_READ: u64 = 512 * 1024;

#[derive(Clone, Debug)]
pub struct Workspace { root: PathBuf }

#[derive(Debug, Serialize, Deserialize)]
pub struct Entry { pub name: String, pub path: String, pub directory: bool }

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FileAction {
    Write { path: String, content: String },
    Edit { path: String, old: String, new: String },
    Run { program: String, args: Vec<String> },
}
impl FileAction {
    pub fn needs_approval(&self) -> bool { true }
}

impl Workspace {
    pub fn open(path: &Path) -> Result<Self> {
        let root = path.canonicalize().map_err(|e| e.to_string())?;
        if !root.is_dir() { return Err("Workspace must be a directory".into()); }
        Ok(Self { root })
    }
    pub fn root(&self) -> &Path { &self.root }
    fn resolve(&self, relative: &str) -> Result<PathBuf> {
        let rel = Path::new(relative);
        if rel.components().any(|c| !matches!(c, Component::Normal(_) | Component::CurDir)) {
            return Err("Use a workspace-relative path without parent segments".into());
        }
        let joined = self.root.join(rel);
        let mut ancestor = joined.as_path();
        while !ancestor.exists() {
            ancestor = ancestor.parent().ok_or("Invalid path")?;
        }
        let real = ancestor.canonicalize().map_err(|e| e.to_string())?;
        if !real.starts_with(&self.root) { return Err("Path leaves the workspace".into()); }
        Ok(joined)
    }
    pub fn list(&self, path: &str) -> Result<Vec<Entry>> {
        let dir = self.resolve(path)?;
        let mut entries = Vec::new();
        for item in fs::read_dir(dir).map_err(|e| e.to_string())? {
            let item = item.map_err(|e| e.to_string())?;
            let name = item.file_name().to_string_lossy().into_owned();
            if matches!(name.as_str(), ".git" | "node_modules" | "target" | ".next") { continue; }
            let ty = item.file_type().map_err(|e| e.to_string())?;
            if ty.is_symlink() { continue; }
            let path = if path.is_empty() { name.clone() } else { format!("{}/{}", path.trim_end_matches('/'), name) };
            entries.push(Entry { name, path, directory: ty.is_dir() });
        }
        entries.sort_by(|a,b| b.directory.cmp(&a.directory).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
        Ok(entries)
    }
    pub fn read(&self, path: &str) -> Result<String> {
        let file = self.resolve(path)?;
        let meta = fs::metadata(&file).map_err(|e| e.to_string())?;
        if !meta.is_file() || meta.len() > MAX_READ { return Err("Expected a text file smaller than 512 KiB".into()); }
        fs::read_to_string(file).map_err(|e| e.to_string())
    }
    pub fn write(&self, path: &str, content: &str) -> Result<()> {
        if content.len() as u64 > MAX_READ { return Err("File exceeds 512 KiB".into()); }
        let file = self.resolve(path)?;
        if file == self.root { return Err("Expected a file path".into()); }
        if let Some(parent) = file.parent() { fs::create_dir_all(parent).map_err(|e| e.to_string())?; }
        fs::write(file, content).map_err(|e| e.to_string())
    }
    pub fn edit(&self, path: &str, old: &str, new: &str) -> Result<()> {
        let content = self.read(path)?;
        if old.is_empty() || content.matches(old).count() != 1 {
            return Err("Old text must occur exactly once".into());
        }
        self.write(path, &content.replacen(old, new, 1))
    }
    pub fn skills(&self) -> Vec<String> {
        self.list(".agents/skills").unwrap_or_default().into_iter()
            .filter(|e| e.directory && self.read(&format!("{}/SKILL.md", e.path)).is_ok())
            .map(|e| e.name).collect()
    }
    pub fn read_skill(&self, name: &str) -> Result<String> {
        if !self.skills().iter().any(|s| s == name) { return Err("Unknown skill".into()); }
        self.read(&format!(".agents/skills/{name}/SKILL.md"))
    }
}
