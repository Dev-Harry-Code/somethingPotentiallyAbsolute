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
    Delete { paths: Vec<String> },
    Download { url: String, path: String },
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
    /// Move a workspace file to the system Trash / Recycle Bin (recoverable). Directories are refused.
    /// Resolve a workspace-relative destination for a download and create its parent
    /// directories. Refuses the workspace root and any path escaping it.
    pub fn prepare_download(&self, path: &str) -> Result<PathBuf> {
        let file = self.resolve(path)?;
        if file == self.root { return Err("Expected a file path".into()); }
        if let Some(parent) = file.parent() { fs::create_dir_all(parent).map_err(|e| e.to_string())?; }
        Ok(file)
    }
    pub fn delete(&self, path: &str) -> Result<()> {
        let file = self.resolve(path)?;
        if file == self.root { return Err("Expected a file path".into()); }
        let meta = fs::metadata(&file).map_err(|e| format!("Cannot delete {path}: {e}"))?;
        if !meta.is_file() { return Err(format!("{path} is not a file — only files can be deleted")); }
        trash::delete(&file).map_err(|e| format!("Cannot move {path} to the Recycle Bin: {e}"))
    }
    pub fn edit(&self, path: &str, old: &str, new: &str) -> Result<()> {
        let content = self.read(path)?;
        if old.is_empty() {
            return Err("Old text must not be empty. Read the file and copy the exact text you want to replace.".into());
        }
        let count = content.matches(old).count();
        if count == 0 {
            return Err(format!("Text not found in {path}. Read the file and copy the text EXACTLY, including indentation and newlines. Do not create a new file to work around this."));
        }
        if count > 1 {
            return Err(format!("Text occurs {count} times in {path}. Include more surrounding lines so the match is unique."));
        }
        self.write(path, &content.replacen(old, new, 1))
    }
    /// Compact recursive listing of workspace files (relative paths, one per line when joined).
    /// Skips generated/heavy directories and symlinks, caps depth and entry count. Used to orient
    /// small models that would otherwise guess file names and create duplicates.
    pub fn tree(&self, max_entries: usize) -> Vec<String> {
        const SKIP: &[&str] = &[".git",".hg",".svn","node_modules","target",".next","dist","build",".venv","venv","__pycache__",".reverse-engineering",".idea",".vscode"];
        fn walk(dir: &std::path::Path, prefix: &str, depth: usize, out: &mut Vec<String>, max: usize) {
            if out.len() >= max || depth > 6 { return; }
            let Ok(read) = fs::read_dir(dir) else { return };
            let mut items: Vec<_> = read.flatten().collect();
            items.sort_by_key(|item| item.file_name().to_string_lossy().to_lowercase());
            for item in items {
                if out.len() >= max { return; }
                let name = item.file_name().to_string_lossy().into_owned();
                if SKIP.contains(&name.as_str()) { continue; }
                let Ok(ty) = item.file_type() else { continue };
                if ty.is_symlink() { continue; }
                let rel = if prefix.is_empty() { name.clone() } else { format!("{prefix}/{name}") };
                if ty.is_dir() { walk(&item.path(), &rel, depth + 1, out, max); }
                else { out.push(rel); }
            }
        }
        let mut out = Vec::new();
        walk(&self.root, "", 0, &mut out, max_entries);
        out
    }
    /// Normalized `stem.ext` for a path, with trailing duplicate markers removed
    /// (`-v2`, `_copy`, `-fixed`, `(1)` …). Used for the near-copy detection below.
    fn normalized_stem(path: &str) -> Option<String> {
        let file = std::path::Path::new(path);
        let mut stem = file.file_stem()?.to_string_lossy().to_lowercase();
        loop {
            let before = stem.clone();
            for suffix in ["-v2","-v3","-v4","-v5","_v2","_v3","_v4","_v5","-copy","_copy","-new","_new","-old","_old","-fixed","_fixed","-updated","_updated","-final","_final","-draft","_draft","-backup","_backup","-bak","_bak","(1)","(2)","(3)","(4)"," 2"," 3"] {
                if let Some(stripped) = stem.strip_suffix(suffix) {
                    stem = stripped.trim_end_matches(['-','_',' ']).to_string();
                }
            }
            if stem == before { break; }
        }
        match file.extension().map(|e| e.to_string_lossy().to_lowercase()) {
            Some(ext) if !ext.is_empty() => Some(format!("{stem}.{ext}")),
            _ => Some(stem),
        }
    }
    /// If `path` does not exist but a file with the same normalized stem does (e.g. `app-v2.ts`
    /// when `app.ts` exists), return that file's workspace-relative path. Used to warn the user
    /// that the agent is about to create a near-copy of an existing file instead of editing it.
    pub fn similar_file(&self, path: &str) -> Option<String> {
        let target = Self::normalized_stem(path)?;
        let files = self.tree(400);
        if files.iter().any(|candidate| candidate == path) { return None; }
        files.into_iter()
            .find(|candidate| Self::normalized_stem(candidate).as_deref() == Some(target.as_str()))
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
