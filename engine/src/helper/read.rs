//! The `read` frame: one small file under a clone of the last scan, `<config>/skills` or
//! `<config>/plugins` (spec Section 8; the worker skill's file, D20), or a job's
//! `<config>/jobs/<id>/state.json` (F8: where a held call's text is, its `needs`), `<id>` a
//! `claude` id (`domain::agents::is_claude_id`); the rest of `<config>/jobs` is refused. Also a
//! file the helper's own stage folder holds, `<state dir>/attachments/…` (issue #67: an automated
//! QA run's screenshots, which the run saves in its staged work folder).
//!
//! The path is absolute and has no `..`. A `*` component stands for each entry of its
//! folder, in name order, depth first, and the first path that is a file wins; it is allowed
//! under `<config>/plugins` only, where a plugin skill sits at
//! `plugins/cache/<marketplace>/<plugin>/<version>/skills/<name>/SKILL.md` (claim 12): three
//! `*` for a plain skill name, two around the plugin for a `plugin:name`
//! (`domain::skill::skill_paths`). Every root and every file is compared by its canonical
//! path, by components, so a symlink out of the roots is outside them.

use std::ffi::OsString;
use std::fs::{self, File};
use std::io::Read as _;
use std::path::{Component, Path, PathBuf};

use super::exec::{Refusal, inside_a_clone};
use crate::domain::agents::is_claude_id;
use crate::host::protocol::HelperErrorCode;

/// The largest file a `read` may ask for: 256 KiB.
const MAX_READ_BYTES: u64 = 256 * 1024;

/// The component that stands for each entry of its folder.
const STAR: &str = "*";

/// The one file of a job's folder a `read` may ask for.
const JOB_STATE: &str = "state.json";

/// A file `read` found: its path (the request's, with each `*` expanded) and its bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Found {
    /// The request's path with each `*` expanded.
    pub path: PathBuf,
    /// The file's bytes.
    pub bytes: Vec<u8>,
}

/// Answers a `read` frame: the file at `path`, or none when it is absent, not a file, or
/// over `max_bytes`. `clones` are the last scan's canonical clones; `config` the helper's
/// `claude` config folder; `staged` the helper's `<state dir>/attachments` (`stage`'s folder).
///
/// # Errors
/// `refused` when `max_bytes` is over [`MAX_READ_BYTES`], `path` is relative or has a `..`,
/// a `*` is outside `<config>/plugins`, the path is under `<config>/jobs` but no job's
/// `state.json`, or it is under none of the roots.
pub(crate) fn read(
    path: &Path,
    max_bytes: u64,
    clones: &[PathBuf],
    config: Option<&Path>,
    staged: Option<&Path>,
) -> Result<Option<Found>, Refusal> {
    let refused = |why: &str| {
        Refusal::new(
            HelperErrorCode::Refused,
            format!("{}: {why}", path.display()),
        )
    };
    if max_bytes > MAX_READ_BYTES {
        return Err(refused("over the 256 KiB a read may ask for"));
    }
    if !path.is_absolute() {
        return Err(refused("not an absolute path"));
    }
    if path
        .components()
        .any(|part| matches!(part, Component::ParentDir))
    {
        return Err(refused("a `..` component"));
    }
    let plugins = config.map(|config| resolve(&config.join("plugins")));
    let mut roots: Vec<PathBuf> = clones.to_vec();
    if let Some(config) = config {
        roots.push(resolve(&config.join("skills")));
    }
    roots.extend(plugins.clone());
    roots.extend(staged.map(resolve));
    if let Some(jobs) = config.map(|config| resolve(&config.join("jobs"))) {
        let asked = resolve(path);
        if let Ok(rest) = asked.strip_prefix(&jobs) {
            if !is_job_state(rest) {
                return Err(refused(
                    "under <config>/jobs but not <config>/jobs/<id>/state.json",
                ));
            }
            roots.push(asked);
        }
    }
    let parts: Vec<Component<'_>> = path.components().collect();
    let star = parts.iter().position(|part| part.as_os_str() == STAR);
    let roots = match star {
        Some(at) => {
            let prefix: PathBuf = parts[..at].iter().collect();
            let Some(plugins) = plugins.filter(|plugins| resolve(&prefix).starts_with(plugins))
            else {
                return Err(refused("a `*` outside <config>/plugins"));
            };
            vec![plugins]
        }
        None if inside_a_clone(&resolve(path), &roots) => roots,
        None => {
            return Err(refused(
                "not under a scanned clone, <config>/skills, <config>/plugins, a job's state.json or the stage folder",
            ));
        }
    };
    let Some((file, real)) = first_file(PathBuf::new(), &parts, &roots) else {
        return Ok(None);
    };
    // The canonical path checked is the one opened, so a link swapped in after the check
    // is not followed; the reply names the path as asked.
    Ok(read_within(&real, max_bytes).map(|bytes| Found { path: file, bytes }))
}

/// Whether `rest`, a path inside `<config>/jobs`, is `<id>/state.json` with `<id>` a `claude`
/// id.
fn is_job_state(rest: &Path) -> bool {
    let parts: Vec<Component<'_>> = rest.components().collect();
    let [Component::Normal(id), Component::Normal(file)] = parts.as_slice() else {
        return false;
    };
    id.to_str().is_some_and(is_claude_id) && *file == JOB_STATE
}

/// `path` with its longest existing ancestor canonical and the rest as it is: a path that
/// does not exist (yet) compares as the folder it would be in.
fn resolve(path: &Path) -> PathBuf {
    let mut rest: Vec<OsString> = Vec::new();
    let mut base = path;
    loop {
        if let Ok(real) = base.canonicalize() {
            return rest.iter().rev().fold(real, |path, part| path.join(part));
        }
        match (base.parent(), base.file_name()) {
            (Some(parent), Some(name)) => {
                rest.push(name.to_owned());
                base = parent;
            }
            _ => return path.to_path_buf(),
        }
    }
}

/// The first file `base` joined with `parts` names, each `*` expanded over its folder's
/// entries in name order, depth first, that is a file under `roots` (canonical): the path as
/// expanded and its canonical path. An entry whose name is not UTF-8 is passed over: a
/// reply carries paths as text.
fn first_file(
    base: PathBuf,
    parts: &[Component<'_>],
    roots: &[PathBuf],
) -> Option<(PathBuf, PathBuf)> {
    let Some((part, rest)) = parts.split_first() else {
        let real = base.canonicalize().ok()?;
        return (real.is_file() && inside_a_clone(&real, roots)).then_some((base, real));
    };
    if part.as_os_str() != STAR {
        return first_file(base.join(part), rest, roots);
    }
    let mut names: Vec<OsString> = fs::read_dir(&base)
        .ok()?
        .filter_map(|entry| entry.ok().map(|entry| entry.file_name()))
        .filter(|name| name.to_str().is_some())
        .collect();
    names.sort();
    names
        .into_iter()
        .find_map(|name| first_file(base.join(name), rest, roots))
}

/// The bytes of `file`, or none when it cannot be read or holds more than `max_bytes`.
fn read_within(file: &Path, max_bytes: u64) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    let opened = File::open(file).ok()?;
    if !opened.metadata().ok()?.is_file() {
        return None;
    }
    opened
        .take(max_bytes.saturating_add(1))
        .read_to_end(&mut bytes)
        .ok()?;
    (u64::try_from(bytes.len()).ok()? <= max_bytes).then_some(bytes)
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    #[cfg(unix)]
    use super::Found;
    use super::{is_job_state, read, resolve};
    use crate::host::protocol::HelperErrorCode;

    #[test]
    fn resolve_keeps_the_missing_tail_of_a_path() {
        let temp = tempfile::tempdir().unwrap();
        let real = temp.path().canonicalize().unwrap();
        assert_eq!(
            resolve(&temp.path().join("a/b/c.md")),
            real.join("a/b/c.md")
        );
        assert_eq!(resolve(temp.path()), real);
    }

    #[test]
    fn a_job_state_is_a_claude_id_then_state_json() {
        for rest in ["a1b2-c3_D4/state.json", "_x/state.json", "9/state.json"] {
            assert!(is_job_state(Path::new(rest)), "{rest}");
        }
        for rest in [
            "",
            "state.json",
            "a1b2/other.json",
            "a1b2/state.json/x",
            "a1b2/sub/state.json",
            "-a1/state.json",
            "a.b/state.json",
            "a b/state.json",
            "*/state.json",
        ] {
            assert!(!is_job_state(Path::new(rest)), "{rest}");
        }
    }

    #[test]
    fn a_star_in_the_plugins_folder_name_itself_is_no_star_component() {
        // `a*b` is a name, not a pattern: the folder a glob would match is not read, and the
        // path is not refused as a `*` outside the plugins. (No folder is named `a*b` here:
        // Windows allows no `*` in a name.)
        let temp = tempfile::tempdir().unwrap();
        let config = temp.path().join("config");
        let sibling = config.join("plugins/cache/aXb/SKILL.md");
        fs::create_dir_all(sibling.parent().unwrap()).unwrap();
        fs::write(&sibling, "x").unwrap();
        assert_eq!(
            read(
                &config.join("plugins/cache/a*b/SKILL.md"),
                10,
                &[],
                Some(&config),
                None
            ),
            Ok(None)
        );
    }

    /// Where a name may hold a `*` (Windows allows none), a folder literally named `a*b` is
    /// read as that name: the rule answers it, not `found: false` for any name with a `*`.
    #[cfg(unix)]
    #[test]
    fn a_folder_named_with_a_star_is_read_as_that_name() {
        let temp = tempfile::tempdir().unwrap();
        let config = temp.path().join("config");
        let file = config.join("plugins/cache/a*b/SKILL.md");
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, "x").unwrap();
        assert_eq!(
            read(&file, 10, &[], Some(&config), None),
            Ok(Some(Found {
                path: file.clone(),
                bytes: b"x".to_vec()
            }))
        );
    }

    #[test]
    fn without_a_config_folder_only_the_clones_are_roots() {
        let temp = tempfile::tempdir().unwrap();
        let skills = temp.path().join("config/skills/x/SKILL.md");
        let refusal = read(&skills, 10, &[], None, None).unwrap_err();
        assert_eq!(refusal.code, HelperErrorCode::Refused);
        let star = Path::new("/c/plugins/*/SKILL.md");
        assert_eq!(
            read(star, 10, &[], None, None).unwrap_err().code,
            HelperErrorCode::Refused
        );
    }

    /// Issue #67: a file in the helper's stage folder (an automated QA run's screenshot) reads;
    /// one beside it, outside the folder, is refused.
    #[test]
    fn a_file_in_the_stage_folder_reads_and_one_outside_it_is_refused() {
        let temp = tempfile::tempdir().unwrap();
        let staged = temp.path().join("state/attachments");
        let shot = staged.join("qa-run-acme-demo-17-1/QA1.jpg");
        fs::create_dir_all(shot.parent().unwrap()).unwrap();
        fs::write(&shot, "jpeg").unwrap();
        let outside = temp.path().join("state/other.txt");
        fs::write(&outside, "x").unwrap();

        assert_eq!(
            read(&shot, 10, &[], None, Some(&staged)),
            Ok(Some(Found {
                path: shot.clone(),
                bytes: b"jpeg".to_vec()
            }))
        );
        assert_eq!(
            read(&outside, 10, &[], None, Some(&staged))
                .unwrap_err()
                .code,
            HelperErrorCode::Refused
        );
        assert_eq!(
            read(&shot, 10, &[], None, None).unwrap_err().code,
            HelperErrorCode::Refused,
            "no stage folder, no root"
        );
    }
}
