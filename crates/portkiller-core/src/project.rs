//! Project detection: which folder, repo or package a process belongs to

use crate::models::{Project, ProjectKind};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

/// Marker files, most specific first. A git root always wins over these,
/// because a monorepo is one project to the developer.
const MARKERS: &[(&str, ProjectKind)] = &[
    ("package.json", ProjectKind::Node),
    ("Cargo.toml", ProjectKind::Cargo),
    ("go.mod", ProjectKind::Go),
    ("pyproject.toml", ProjectKind::Python),
    ("requirements.txt", ProjectKind::Python),
];

/// Resolves working directories to projects, caching by directory
#[derive(Debug, Default)]
pub struct ProjectDetector {
    cache: HashMap<PathBuf, Option<Project>>,
    home: Option<PathBuf>,
}

impl ProjectDetector {
    pub fn new() -> Self {
        Self {
            cache: HashMap::new(),
            home: home_dir(),
        }
    }

    /// Find the project for a working directory, if there is one
    pub fn detect(&mut self, cwd: &Path) -> Option<Project> {
        if let Some(hit) = self.cache.get(cwd) {
            return hit.clone();
        }
        let found = self.walk(cwd);
        self.cache.insert(cwd.to_path_buf(), found.clone());
        found
    }

    /// Forget cached results, e.g. after a branch switch
    pub fn clear(&mut self) {
        self.cache.clear();
    }

    fn walk(&self, cwd: &Path) -> Option<Project> {
        let mut nearest: Option<(PathBuf, ProjectKind)> = None;
        for dir in cwd.ancestors() {
            // Processes started from `/` or `~` (launchd agents, shells) are not projects
            if dir.parent().is_none() || Some(dir) == self.home.as_deref() {
                break;
            }
            if dir.join(".git").exists() {
                let name = package_name(dir).unwrap_or_else(|| folder_name(dir));
                return Some(Project {
                    id: dir.to_string_lossy().into_owned(),
                    name,
                    root: Some(dir.to_path_buf()),
                    branch: git_branch(dir),
                    kind: ProjectKind::Git,
                });
            }
            if nearest.is_none() {
                if let Some((_, kind)) = MARKERS.iter().find(|(m, _)| dir.join(m).is_file()) {
                    nearest = Some((dir.to_path_buf(), *kind));
                }
            }
        }
        nearest.map(|(dir, kind)| Project {
            id: dir.to_string_lossy().into_owned(),
            name: package_name(&dir).unwrap_or_else(|| folder_name(&dir)),
            root: Some(dir),
            branch: None,
            kind,
        })
    }
}

fn folder_name(dir: &Path) -> String {
    dir.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| dir.to_string_lossy().into_owned())
}

/// `name` from package.json, without pulling in a full parse of every field
fn package_name(dir: &Path) -> Option<String> {
    let text = fs::read_to_string(dir.join("package.json")).ok()?;
    let value: serde_json::Value = serde_json::from_str(&text).ok()?;
    let name = value.get("name")?.as_str()?;
    (!name.is_empty()).then(|| name.to_string())
}

/// Current branch, following `.git` files used by worktrees and submodules
fn git_branch(root: &Path) -> Option<String> {
    let dot_git = root.join(".git");
    let git_dir = if dot_git.is_file() {
        let text = fs::read_to_string(&dot_git).ok()?;
        let target = text.trim().strip_prefix("gitdir:")?.trim();
        root.join(target)
    } else {
        dot_git
    };
    let head = fs::read_to_string(git_dir.join("HEAD")).ok()?;
    let head = head.trim();
    match head.strip_prefix("ref: refs/heads/") {
        Some(branch) => Some(branch.to_string()),
        None => Some(head.chars().take(7).collect()),
    }
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("pk-test-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn git_root_wins_and_reads_branch() {
        let root = temp_dir("git");
        fs::create_dir_all(root.join(".git")).unwrap();
        fs::write(root.join(".git/HEAD"), "ref: refs/heads/v4\n").unwrap();
        fs::write(root.join("package.json"), r#"{"name":"yuva-web"}"#).unwrap();
        let app = root.join("apps/web");
        fs::create_dir_all(&app).unwrap();
        fs::write(app.join("package.json"), r#"{"name":"web"}"#).unwrap();

        let p = ProjectDetector::new().detect(&app).unwrap();
        assert_eq!(p.name, "yuva-web");
        assert_eq!(p.branch.as_deref(), Some("v4"));
        assert_eq!(p.kind, ProjectKind::Git);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn falls_back_to_nearest_marker() {
        let root = temp_dir("marker");
        fs::write(root.join("Cargo.toml"), "[package]").unwrap();
        let p = ProjectDetector::new().detect(&root.join("src")).unwrap();
        assert_eq!(p.kind, ProjectKind::Cargo);
        assert!(p.name.starts_with("pk-test-marker"));
        fs::remove_dir_all(root).unwrap();
    }
}
