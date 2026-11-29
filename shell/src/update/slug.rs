//! The GitHub repository a build updates from, as `owner/name`. Shared with `build.rs`
//! (`#[path]`), which sets `JARVIS_UPDATE_REPO` from the build's own `JARVIS_UPDATE_REPO`, else
//! `GITHUB_REPOSITORY`, else the `origin` remote ([`chosen_repo`]), so no slug is written in a
//! committed file. No dependency: a build script compiles it too.

/// Whether `text` is `owner/name`: two parts of `[A-Za-z0-9._-]`, neither empty, `.` or `..`.
#[must_use]
pub fn is_slug(text: &str) -> bool {
    let mut parts = text.split('/');
    let (Some(owner), Some(name), None) = (parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    [owner, name].iter().all(|part| {
        !part.is_empty()
            && *part != "."
            && *part != ".."
            && part
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
    })
}

/// The `owner/name` of a GitHub remote URL: `git@github.com:o/n.git`, `ssh://git@github.com/o/n`
/// (a port allowed), `https://github.com/o/n.git` (a user part allowed); `None` for another
/// host or any other shape.
#[must_use]
pub fn slug_of_remote(remote: &str) -> Option<String> {
    const HOST: &str = "github.com";
    let remote = remote.trim().trim_end_matches('/');
    let remote = remote.strip_suffix(".git").unwrap_or(remote);
    let at = remote.find(HOST)?;
    // The host itself, not a longer name that ends in it: after `@`, `//`, or at the start.
    let before = &remote[..at];
    if !(before.is_empty() || before.ends_with('@') || before.ends_with("//")) {
        return None;
    }
    let after = &remote[at + HOST.len()..];
    let path = after
        .strip_prefix('/')
        .map_or_else(|| path_after_colon(remote, after), Some)?;
    is_slug(path).then(|| path.to_owned())
}

/// The repository a build names before any remote is read (D18): `jarvis` (the build's
/// `JARVIS_UPDATE_REPO`) when it is set, else `github` (`GITHUB_REPOSITORY`) when it is a slug,
/// else `None` (the `origin` remote decides). An empty `jarvis` counts as unset: an Actions
/// variable that is not set arrives as an empty string.
///
/// # Errors
///
/// A sentence when `jarvis` is set and is not `owner/name`: a build never falls back to another
/// repository than the one it was told.
pub fn chosen_repo(jarvis: Option<&str>, github: Option<&str>) -> Result<Option<String>, String> {
    match jarvis.map(str::trim).filter(|repo| !repo.is_empty()) {
        Some(repo) if is_slug(repo) => Ok(Some(repo.to_owned())),
        Some(_) => Err("JARVIS_UPDATE_REPO is set and is not a GitHub owner/name".to_owned()),
        None => Ok(github.filter(|repo| is_slug(repo)).map(str::to_owned)),
    }
}

/// The path after the host's `:`: `ssh://host:22/o/n` has a port before it, `git@host:o/n`
/// (scp form) has the path at once.
fn path_after_colon<'a>(remote: &str, after: &'a str) -> Option<&'a str> {
    let rest = after.strip_prefix(':')?;
    Some(match rest.split_once('/') {
        Some((port, path))
            if remote.contains("://")
                && !port.is_empty()
                && port.bytes().all(|byte| byte.is_ascii_digit()) =>
        {
            path
        }
        _ => rest,
    })
}

#[cfg(test)]
mod tests {
    use super::{chosen_repo, is_slug, slug_of_remote};

    #[test]
    fn jarvis_update_repo_wins_over_github_repository() {
        assert_eq!(
            chosen_repo(Some("public/jarvis"), Some("private/jarvis")),
            Ok(Some("public/jarvis".to_owned()))
        );
        assert_eq!(
            chosen_repo(None, Some("private/jarvis")),
            Ok(Some("private/jarvis".to_owned()))
        );
        // An Actions variable that is not set is an empty string.
        assert_eq!(
            chosen_repo(Some(""), Some("private/jarvis")),
            Ok(Some("private/jarvis".to_owned()))
        );
        assert_eq!(chosen_repo(None, Some("not a slug")), Ok(None));
        assert_eq!(chosen_repo(None, None), Ok(None));
    }

    #[test]
    fn a_jarvis_update_repo_that_is_no_slug_fails_the_build() {
        assert!(chosen_repo(Some("public"), Some("private/jarvis")).is_err());
        assert!(chosen_repo(Some("a/b/c"), None).is_err());
    }

    #[test]
    fn every_remote_form_gives_its_slug() {
        for remote in [
            "git@github.com:acme/demo.git",
            "git@github.com:acme/demo",
            "ssh://git@github.com/acme/demo.git",
            "ssh://git@github.com:22/acme/demo.git",
            "https://github.com/acme/demo.git",
            "https://github.com/acme/demo/",
            "https://someone@github.com/acme/demo\n",
        ] {
            assert_eq!(
                slug_of_remote(remote).as_deref(),
                Some("acme/demo"),
                "{remote}"
            );
        }
    }

    #[test]
    fn an_scp_remote_keeps_an_owner_of_digits() {
        assert_eq!(
            slug_of_remote("git@github.com:42/demo.git").as_deref(),
            Some("42/demo")
        );
    }

    #[test]
    fn another_host_or_shape_gives_none() {
        for remote in [
            "git@gitlab.com:acme/demo.git",
            "https://notgithub.com/acme/demo",
            "/home/someone/demo",
            "https://github.com/acme",
            "https://github.com/acme/demo/tree/main",
            "https://github.com/acme/../demo",
        ] {
            assert_eq!(slug_of_remote(remote), None, "{remote}");
        }
    }

    #[test]
    fn a_slug_is_two_plain_parts() {
        assert!(is_slug("acme/demo.app"));
        assert!(!is_slug("acme"));
        assert!(!is_slug("acme/demo/x"));
        assert!(!is_slug("acme/de mo"));
        assert!(!is_slug("../demo"));
        assert!(!is_slug("/demo"));
    }
}
