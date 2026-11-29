//! Which clone folders a clone may go into (user-flow P5, D11, review M2 of Task 5, final review
//! Minor 3): one rule, read by the helper before a clone ([`refusal`], `helper::clone::plan`) and
//! by the controller when it picks a machine's clone folder (`host::clone_root`), so the engine
//! never names a folder its helper refuses. Pure: the paths are read by their text only (a clone
//! folder that is a symlink out of the home passes, review M1).

use std::path::{Component, Path};

/// Why `root` takes no clone on a machine whose home is `home`, in words; none when it may: it
/// starts at a root with no `..` or `.`, under `home` (or `home` itself), and under no hidden
/// folder of `home` (never `~/.ssh` or `~/.config`). Native paths: the machine's own (the helper
/// on its machine, the controller on the local machine); a WSL or ssh machine's paths, read on
/// the controller, are `domain::remote_path`'s POSIX strings (P5-R38, which replaces the
/// `has_root` of eb1b4dcd).
#[must_use]
pub(crate) fn refusal(root: &Path, home: &Path) -> Option<String> {
    let plain = root.is_absolute()
        && !root
            .components()
            .any(|part| matches!(part, Component::ParentDir | Component::CurDir));
    if !plain || !root.starts_with(home) {
        return Some(format!(
            "the clone folder {} is not a folder under the home folder {}",
            root.display(),
            home.display()
        ));
    }
    let hidden = root.strip_prefix(home).is_ok_and(|below| {
        below
            .components()
            .any(|part| part.as_os_str().to_string_lossy().starts_with('.'))
    });
    hidden.then(|| {
        format!(
            "the clone folder {} is under a hidden folder of the home folder",
            root.display()
        )
    })
}
