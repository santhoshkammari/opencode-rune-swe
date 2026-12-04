//! OpenCode skills and workflows in the workspace: `SKILL.md` files with their frontmatter.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

#[derive(Clone, Debug)]
pub struct Skill {
    pub name: String,
    pub description: String,
    pub path: String,
    pub workflow: bool,
}

fn dir() -> PathBuf {
    crate::dirs::workspace().join("opencode")
}

fn frontmatter(text: &str, key: &str) -> String {
    let body = text.strip_prefix("---").and_then(|t| t.split("\n---").next()).unwrap_or("");
    body.lines().find_map(|l| l.strip_prefix(&format!("{key}:"))).map(|v| v.trim().trim_matches('"').to_string()).unwrap_or_default()
}

fn walk(dir: &Path, workflow: bool, out: &mut Vec<Skill>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            walk(&p, workflow, out);
        } else if p.file_name().is_some_and(|n| n == "SKILL.md") {
            let text = std::fs::read_to_string(&p).unwrap_or_default();
            let dir_name = p.parent().and_then(|d| d.file_name()).map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            let name = Some(frontmatter(&text, "name")).filter(|n| !n.is_empty()).unwrap_or(dir_name);
            out.push(Skill { name, description: frontmatter(&text, "description"), path: p.display().to_string(), workflow });
        }
    }
}

/// Every skill and workflow, skills first, each group by name.
pub fn list() -> Vec<Skill> {
    let root = dir();
    let mut out = vec![];
    walk(&root.join("skills"), false, &mut out);
    walk(&root.join("workflows"), true, &mut out);
    out.sort_by(|a, b| (a.workflow, a.name.to_lowercase()).cmp(&(b.workflow, b.name.to_lowercase())));
    out
}

pub fn json(list: &[Skill]) -> Value {
    json!(list.iter().map(|s| json!({ "name": s.name, "description": s.description, "path": s.path, "workflow": s.workflow })).collect::<Vec<_>>())
}
