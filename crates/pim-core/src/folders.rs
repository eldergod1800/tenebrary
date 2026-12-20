//! Note folders: "/"-separated paths stored on each note ("Linux/NixOS").
//! Empty folders the user created are remembered in the vault's `meta`
//! table, so a folder exists if it holds notes or was made on purpose.

/// Normalizes a folder path: trims each part, drops empty, "." and ".."
/// parts, and turns "\" into "/". "" means "no folder".
pub fn clean(path: &str) -> String {
    path.replace('\\', "/")
        .split('/')
        .map(str::trim)
        .filter(|p| !p.is_empty() && *p != "." && *p != "..")
        .collect::<Vec<_>>()
        .join("/")
}

/// "a/b/c" → "a/b"; "a" → "".
pub fn parent(path: &str) -> &str {
    path.rfind('/').map(|i| &path[..i]).unwrap_or("")
}

/// The last part: "a/b/c" → "c".
pub fn name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// "a/b/c" → ["a", "a/b", "a/b/c"].
pub fn with_ancestors(path: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for part in path.split('/').filter(|p| !p.is_empty()) {
        if !cur.is_empty() {
            cur.push('/');
        }
        cur.push_str(part);
        out.push(cur.clone());
    }
    out
}

/// Whether `path` is `folder` or inside it.
pub fn is_within(path: &str, folder: &str) -> bool {
    path == folder || (path.starts_with(folder) && path.as_bytes().get(folder.len()) == Some(&b'/'))
}

/// `path` with its `from` prefix replaced by `to` (for renames and moves).
pub fn reparent(path: &str, from: &str, to: &str) -> String {
    debug_assert!(is_within(path, from));
    let rest = &path[from.len()..];
    clean(&format!("{to}{rest}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn paths() {
        assert_eq!(clean(" Linux / /NixOS/ "), "Linux/NixOS");
        assert_eq!(clean("../a/./b"), "a/b");
        assert_eq!(clean("a\\b"), "a/b");
        assert_eq!(parent("a/b/c"), "a/b");
        assert_eq!(parent("a"), "");
        assert_eq!(name("a/b/c"), "c");
        assert_eq!(with_ancestors("a/b/c"), ["a", "a/b", "a/b/c"]);
        assert!(is_within("a/b", "a") && is_within("a", "a") && !is_within("ab", "a"));
        assert_eq!(reparent("Linux/NixOS/x", "Linux", "Computers/Linux"), "Computers/Linux/NixOS/x");
        assert_eq!(reparent("Old", "Old", ""), "");
    }
}
