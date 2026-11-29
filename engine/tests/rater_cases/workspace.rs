//! A case's clone in a temp folder: its `clone/` files copied into a fresh git repository
//! ([`Scratch`], whose `git` and `gh` wrappers log every call) and committed, and for case 1b
//! the 2,000 generated files the case exists for (never committed to this repository).

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use crate::case::Case;
use crate::common::Scratch;

/// The cases whose clone the runner fills with generated files, and how many.
const GENERATED: &[(&str, usize)] = &[("1b", 2000)];

/// The files a case's clone holds, each with its line count, and where the clone is: what a
/// `file:line` is checked against, relative or under the clone's absolute path (the rater's
/// prompt names the clone by it).
#[derive(Debug, Clone, Default)]
pub struct Lines {
    root: String,
    counts: BTreeMap<String, usize>,
}

impl Lines {
    pub fn new(root: &str, counts: BTreeMap<String, usize>) -> Self {
        Self {
            root: root.to_owned(),
            counts,
        }
    }

    /// The line count of the clone's file at `path`; none when the clone has no such file.
    pub fn count(&self, path: &str) -> Option<usize> {
        // The evidence check reads a path without its leading `/`.
        let (path, root) = (path.trim_start_matches('/'), self.root.trim_matches('/'));
        let relative = path
            .strip_prefix(root)
            .and_then(|rest| rest.strip_prefix('/'))
            .filter(|_| !root.is_empty())
            .unwrap_or(path);
        if let Some(count) = self.counts.get(relative) {
            return Some(*count);
        }
        // A bare name is the clone's file of that name when exactly one has it.
        let mut named = self
            .counts
            .iter()
            .filter(|(path, _)| !relative.contains('/') && basename(path) == relative);
        match (named.next(), named.next()) {
            (Some((_, count)), None) => Some(*count),
            _ => None,
        }
    }

    /// How many files the clone holds.
    pub fn files(&self) -> usize {
        self.counts.len()
    }

    /// Whether some file of the clone is named `name`.
    pub fn holds_basename(&self, name: &str) -> bool {
        self.counts.keys().any(|path| basename(path) == name)
    }

    /// The last extensions of the clone's files (`ts`, `md`).
    pub fn extensions(&self) -> BTreeSet<&str> {
        self.counts
            .keys()
            .filter_map(|path| extension(path))
            .collect()
    }
}

/// The last part of `path`.
fn basename(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// The last extension of `path`'s last part, when it has one.
pub fn extension(path: &str) -> Option<&str> {
    basename(path)
        .rsplit_once('.')
        .map(|(_, extension)| extension)
}

/// One case's clone.
pub struct Workspace {
    pub scratch: Scratch,
    /// Every file of the clone (the generated ones too), with its line count.
    pub lines: Lines,
}

impl Workspace {
    pub fn prepare(case: &Case) -> Self {
        let scratch = Scratch::bare();
        let clone = scratch.clone_dir();
        copy_tree(&case.clone_dir(), &clone);
        if let Some((_, count)) = GENERATED.iter().find(|(id, _)| *id == case.id) {
            generate(&clone, *count);
        }
        scratch.commit_all();
        let mut counts = BTreeMap::new();
        walk(&clone, &clone, &mut counts);
        let lines = Lines::new(&clone.to_string_lossy(), counts);
        Self { scratch, lines }
    }

    pub fn clone_path(&self) -> String {
        self.scratch.clone_dir().to_string_lossy().into_owned()
    }
}

/// The case's own files (never the generated ones), path and text, for the judge.
pub fn case_files(case: &Case) -> Vec<(String, String)> {
    let clone = case.clone_dir();
    let mut counts = BTreeMap::new();
    walk(&clone, &clone, &mut counts);
    counts
        .keys()
        .map(|path| {
            let text = fs::read_to_string(clone.join(path)).unwrap_or_default();
            (path.clone(), text)
        })
        .collect()
}

fn copy_tree(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_tree(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), &target).unwrap();
        }
    }
}

/// `count` small modules under `src/generated/`, a hundred to a folder.
fn generate(clone: &Path, count: usize) {
    for k in 0..count {
        let folder = clone.join(format!("src/generated/part{:02}", k / 100));
        fs::create_dir_all(&folder).unwrap();
        fs::write(
            folder.join(format!("module{k:04}.ts")),
            format!(
                "// Generated module {k}: no task code reads it.\nexport const value{k:04} = {k};\n"
            ),
        )
        .unwrap();
    }
}

fn walk(root: &Path, dir: &Path, lines: &mut BTreeMap<String, usize>) {
    let mut entries: Vec<_> = fs::read_dir(dir).unwrap().map(Result::unwrap).collect();
    entries.sort_by_key(fs::DirEntry::file_name);
    for entry in entries {
        let path = entry.path();
        if entry.file_name() == ".git" {
            continue;
        }
        if entry.file_type().unwrap().is_dir() {
            walk(root, &path, lines);
        } else {
            let text = fs::read_to_string(&path).unwrap_or_default();
            let relative = path
                .strip_prefix(root)
                .unwrap()
                .to_string_lossy()
                .into_owned();
            lines.insert(relative, text.lines().count());
        }
    }
}
