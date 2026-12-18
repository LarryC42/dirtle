//! `.gitignore` rules for the folder being shown, when it sits inside a git repository.

use ignore::gitignore::{Gitignore, GitignoreBuilder};
use std::path::Path;

/// One matcher per `.gitignore` from `dir` up to the repository root (the folder holding `.git`).
/// Empty when `dir` is not inside a repository.
pub fn for_dir(dir: &Path) -> Vec<Gitignore> {
    let Some(root) = dir.ancestors().find(|a| a.join(".git").exists()) else {
        return Vec::new();
    };
    dir.ancestors()
        .take_while(|a| a.starts_with(root))
        .filter_map(|a| {
            let file = a.join(".gitignore");
            if !file.is_file() {
                return None;
            }
            let mut b = GitignoreBuilder::new(a);
            b.add(&file);
            b.build().ok()
        })
        .collect()
}

/// True when any rule ignores `path` (directly, or through a parent folder).
pub fn is_ignored(rules: &[Gitignore], path: &Path, is_dir: bool) -> bool {
    rules.iter().any(|g| g.matched_path_or_any_parents(path, is_dir).is_ignore())
}
