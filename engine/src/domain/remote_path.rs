//! A WSL or ssh machine's paths as the controller reads them (P5-R38): POSIX strings, joined
//! with `/` and split on `/` only, whatever the controller's own system is. A Windows
//! controller's path rules would join `/home/dev` and `Repositories` as `/home/dev\Repositories`,
//! a folder the Linux helper reads as `dev\Repositories` under `/home`. The local machine keeps
//! its native paths (`domain::clone_folder`); this module holds no native path type, and a
//! test of `host` checks that by its text.

/// The fallback clone folder's name under the home folder (D11).
const REPOSITORIES: &str = "Repositories";

/// The parts of POSIX path `path` between its slashes, the empty ones dropped.
fn parts(path: &str) -> Vec<&str> {
    path.split('/').filter(|part| !part.is_empty()).collect()
}

/// `base` and `name` joined with one `/`.
#[must_use]
pub(crate) fn join(base: &str, name: &str) -> String {
    format!("{}/{name}", base.trim_end_matches('/'))
}

/// [`super::clone_folder::refusal`] for a remote machine whose home is `home`: why `root` takes
/// no clone, in words; none when it may (it starts at `/` with no `..` or `.`, under `home` or
/// `home` itself, under no hidden folder of `home`).
#[must_use]
pub(crate) fn refusal(root: &str, home: &str) -> Option<String> {
    let (root_parts, home_parts) = (parts(root), parts(home));
    let plain =
        root.starts_with('/') && !root_parts.iter().any(|part| *part == ".." || *part == ".");
    if !plain || !root_parts.starts_with(&home_parts) {
        return Some(format!(
            "the clone folder {root} is not a folder under the home folder {home}"
        ));
    }
    root_parts[home_parts.len()..]
        .iter()
        .any(|part| part.starts_with('.'))
        .then(|| format!("the clone folder {root} is under a hidden folder of the home folder"))
}

/// `host::clone_root` for a remote machine: its first clone folder of `roots` that
/// [`refusal`] accepts and is not `home` itself (P5-R23), else `<home>/Repositories`.
#[must_use]
pub(crate) fn clone_root(roots: &[&str], home: &str) -> String {
    roots
        .iter()
        .find(|root| parts(root) != parts(home) && refusal(root, home).is_none())
        .map_or_else(|| join(home, REPOSITORIES), |root| (*root).to_owned())
}

#[cfg(test)]
mod tests {
    use super::{clone_root, join, refusal};

    /// P5-R38: a remote path is joined with `/` and never the controller's separator.
    #[test]
    fn a_remote_path_is_joined_with_a_slash_only() {
        assert_eq!(join("/home/dev", "Repositories"), "/home/dev/Repositories");
        assert_eq!(join("/home/dev/", "Repositories"), "/home/dev/Repositories");
        let fallback = clone_root(&[], "/home/dev");
        assert_eq!(fallback, "/home/dev/Repositories");
        assert!(!fallback.contains('\\'), "{fallback}");
    }

    #[test]
    fn a_remote_root_is_read_by_its_slashes() {
        assert_eq!(refusal("/home/dev/code", "/home/dev"), None);
        assert!(refusal("/home/developer/code", "/home/dev").is_some());
        assert!(refusal("/home/dev/.config/x", "/home/dev").is_some());
        assert!(refusal("code", "/home/dev").is_some());
        assert!(refusal("/home/dev/../x", "/home/dev").is_some());
    }
}
