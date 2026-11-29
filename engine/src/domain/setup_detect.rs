//! The detection of a repository's Setup (user-flow spec §7): a clone's files in,
//! a [`SetupProposal`] out. It reads no disk: the caller lists the clone's files and reads the
//! ones [`files_to_read`] names, and passes both as [`FileFacts`].
//!
//! It sets the rows a file can name, each with its [`SetupSource::Found`] file: the install (from
//! the lock file), the checks (package scripts, cargo, Makefile targets, pytest), the parts of a
//! monorepo (each with its own checks), the PR template and the reviewers. The dev server and
//! what no file names are [`gaps`], which the setup call fills. A row the detection sets with no
//! file behind it ("no tests found", "no CODEOWNERS") is listed `proposed`: every row it sets
//! has its source listed. It never sets `cleared`. The install and each check are also proposed
//! as allow list entries ([`propose_allow_list`]): exact, not granted, `proposed` (user-flow P2
//! Task 5), which grant nothing until the user ticks them.
//!
//! Parts run through their manager, which is the lock file's, else `pnpm-workspace.yaml`'s
//! (pnpm), else the `packageManager` field's, else npm. The pnpm and npm forms are checked
//! against their docs only; the yarn (`yarn workspace <name> run <script>`) and bun
//! (`bun run --filter <name> <script>`) forms are taken from their docs and unchecked against the
//! real tools. A part command is skipped when its manager needs a package name the part has not,
//! or when a name or folder in it holds whitespace (a command splits on whitespace).
//!
//! [`files_to_read`] names the manifests one to three folders deep (`a/package.json` to
//! `a/b/c/package.json`): a part deeper than that is listed by its workspace glob but has no
//! checks, since its manifest was not read.
//!
//! TOML is read with the `toml` crate. The engine has no YAML crate, so
//! [`workspace_globs_of_pnpm`] reads one key of `pnpm-workspace.yaml` itself: the `packages:`
//! list, as a block list or a one-line `[a, b]` list, with quotes and comments. A flow list that
//! runs over several lines (`packages: [a,` then `b]`) is not supported: it reads as the items of
//! its first line.

use std::collections::{BTreeMap, BTreeSet};

use super::repo_setup::{
    AllowEntry, AllowMatch, AllowSource, Command, Part, RepoSetup, Reviewers, SetupProposal,
    SetupRow, SetupSource,
};

/// The files at a repository's root whose text the detection reads.
pub const READ_FILES: &[&str] = &[
    "package.json",
    "pnpm-workspace.yaml",
    "Cargo.toml",
    "Makefile",
    "pyproject.toml",
];

/// A clone's files: every path (relative to the root, with `/`) and the text of the ones the
/// detection reads. A file in `texts` but not in `paths` is ignored.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FileFacts {
    /// Every file of the clone.
    pub paths: Vec<String>,
    /// The text of each file [`files_to_read`] names.
    pub texts: BTreeMap<String, String>,
}

/// What the setup call still has to fill after the detection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Gap {
    /// The whole repository's dev server: no file names it.
    DevServer,
    /// No check was found: the Checks row is empty.
    Checks,
    /// The dev server of the part at this folder.
    PartDevServer(String),
}

/// The files of `paths` whose text [`detect`] reads: [`READ_FILES`], and each `package.json` and
/// `Cargo.toml` in a folder of one to three levels, which may be a part's manifest (the parts
/// are known only after the root files are read, so the caller reads every candidate).
#[must_use]
pub fn files_to_read(paths: &[String]) -> Vec<String> {
    paths
        .iter()
        .filter(|path| {
            READ_FILES.contains(&path.as_str())
                || (is_manifest(path) && (1..=3).contains(&depth(path)) && !vendored(path))
        })
        .cloned()
        .collect()
}

/// The proposal for a clone: see the module head.
#[must_use]
pub fn detect(facts: &FileFacts) -> SetupProposal {
    let clone = Reading::new(facts);
    let mut setup = RepoSetup::default();
    let mut sources = BTreeMap::new();

    let manager = clone.manager();
    if let Some((file, command)) = clone.install() {
        setup.install = Some(command);
        sources.insert(SetupRow::Install, found(file));
    }

    let parts = clone.parts(manager);
    let root_checks = clone.root_checks(manager, !parts.is_empty());
    let no_tests = root_checks.is_empty() && parts.iter().all(|part| part.checks.is_empty());
    if let Some((file, _)) = root_checks.first() {
        setup.checks = Some(
            root_checks
                .iter()
                .map(|(_, command)| command.clone())
                .collect(),
        );
        sources.insert(SetupRow::Checks, found(file));
    } else if no_tests {
        setup.checks = Some(Vec::new());
        sources.insert(SetupRow::Checks, SetupSource::Proposed);
    }
    if let Some((file, parts)) = parts.into_listed() {
        setup.parts = Some(parts);
        sources.insert(SetupRow::Parts, found(file));
    }

    if let Some(template) = PR_TEMPLATES.iter().find(|path| clone.has(path)) {
        setup.pr_template = Some((*template).to_owned());
        sources.insert(SetupRow::PrTemplate, found(template));
    }
    if let Some(owners) = CODEOWNERS.iter().find(|path| clone.has(path)) {
        setup.reviewers = Some(Reviewers::Codeowners);
        sources.insert(SetupRow::Reviewers, found(owners));
    } else {
        setup.reviewers = Some(Reviewers::None);
        sources.insert(SetupRow::Reviewers, SetupSource::Proposed);
    }

    let mut proposal = SetupProposal {
        setup,
        sources,
        no_tests,
    };
    propose_allow_list(&mut proposal);
    proposal
}

/// The allow list entries of `install` and `checks`: each command once, exact, not granted,
/// `proposed`, the install first.
#[must_use]
pub(crate) fn proposed_entries(install: Option<&Command>, checks: &[Command]) -> Vec<AllowEntry> {
    let mut entries: Vec<AllowEntry> = Vec::new();
    for command in install.into_iter().chain(checks) {
        let text = command.to_string();
        if !entries.iter().any(|entry| entry.text == text) {
            entries.push(AllowEntry::new(
                text,
                AllowMatch::Exact,
                false,
                AllowSource::Proposed,
            ));
        }
    }
    entries
}

/// Sets `proposal`'s allow list row to the [`proposed_entries`] of its install and checks,
/// `proposed`; with neither, no row. The setup call runs it again once it filled the checks.
pub(crate) fn propose_allow_list(proposal: &mut SetupProposal) {
    let setup = &mut proposal.setup;
    let entries = proposed_entries(
        setup.install.as_ref(),
        setup.checks.as_deref().unwrap_or(&[]),
    );
    if entries.is_empty() {
        setup.allow_list = None;
        proposal.sources.remove(&SetupRow::AllowList);
    } else {
        setup.allow_list = Some(entries);
        proposal
            .sources
            .insert(SetupRow::AllowList, SetupSource::Proposed);
    }
}

/// What the setup call fills: the dev server of the repository and of each part, and the
/// checks when none was found.
#[must_use]
pub fn gaps(proposal: &SetupProposal) -> Vec<Gap> {
    let setup = &proposal.setup;
    let mut gaps = Vec::new();
    if setup.dev_server.is_none() {
        gaps.push(Gap::DevServer);
    }
    if proposal.no_tests {
        gaps.push(Gap::Checks);
    }
    for part in setup.parts.iter().flatten() {
        if part.dev_server.is_none() {
            gaps.push(Gap::PartDevServer(part.path.clone()));
        }
    }
    gaps
}

fn found(file: &str) -> SetupSource {
    SetupSource::Found {
        file: file.to_owned(),
    }
}

/// The PR template's paths, the first that exists wins.
const PR_TEMPLATES: [&str; 4] = [
    ".github/pull_request_template.md",
    ".github/PULL_REQUEST_TEMPLATE.md",
    "docs/pull_request_template.md",
    "pull_request_template.md",
];

/// The CODEOWNERS paths, the first that exists wins.
const CODEOWNERS: [&str; 3] = [".github/CODEOWNERS", "CODEOWNERS", "docs/CODEOWNERS"];

/// The package scripts that are checks, in the order they run.
const CHECK_SCRIPTS: [&str; 4] = ["lint", "typecheck", "check", "test"];

/// The Makefile targets that are checks, in the order they run.
const CHECK_TARGETS: [&str; 3] = ["lint", "check", "test"];

/// A JavaScript package manager, known by its lock file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Manager {
    Pnpm,
    Npm,
    Yarn,
    Bun,
}

impl Manager {
    /// The command that runs the script `name` of the package at the root.
    fn run(self, name: &str) -> String {
        let program = match self {
            Self::Pnpm => "pnpm",
            Self::Npm => "npm",
            Self::Yarn => "yarn",
            Self::Bun => "bun",
        };
        format!("{program} run {name}")
    }

    /// The manager a `packageManager` field names (`pnpm@9.1.0`, `yarn@4.0.0`).
    fn named(field: &str) -> Option<Self> {
        match field.split('@').next()? {
            "pnpm" => Some(Self::Pnpm),
            "npm" => Some(Self::Npm),
            "yarn" => Some(Self::Yarn),
            "bun" => Some(Self::Bun),
            _ => None,
        }
    }

    /// The command that runs the script `script` of the part in the folder `path` from the
    /// root, each manager in its own form: `pnpm --filter <name> run <script>` (by `./<path>`
    /// with no name), `yarn workspace <name> run <script>`, `bun run --filter <name> <script>`,
    /// `npm run <script> -w <path>`. None when the manager needs a name and the part has none, or
    /// when a name or a path in the command holds whitespace, which [`Command::parse`] would
    /// split into two arguments.
    fn run_in(self, script: &str, name: Option<&str>, path: &str) -> Option<String> {
        let named = name.filter(|name| !has_space(name));
        let folder = || (!has_space(path)).then_some(path);
        match self {
            Self::Pnpm => match named {
                Some(name) => Some(format!("pnpm --filter {name} run {script}")),
                None if name.is_none() => {
                    Some(format!("pnpm --filter ./{} run {script}", folder()?))
                }
                None => None,
            },
            Self::Yarn => Some(format!("yarn workspace {} run {script}", named?)),
            Self::Bun => Some(format!("bun run --filter {} {script}", named?)),
            Self::Npm => Some(format!("npm run {script} -w {}", folder()?)),
        }
    }
}

/// The lock files, in the order that picks the install: the file, the install command, and the
/// package manager it means (none for a lock of another ecosystem).
const LOCKS: [(&str, &str, Option<Manager>); 7] = [
    (
        "pnpm-lock.yaml",
        "pnpm install --frozen-lockfile",
        Some(Manager::Pnpm),
    ),
    ("package-lock.json", "npm ci", Some(Manager::Npm)),
    ("yarn.lock", "yarn install --immutable", Some(Manager::Yarn)),
    (
        "bun.lockb",
        "bun install --frozen-lockfile",
        Some(Manager::Bun),
    ),
    (
        "bun.lock",
        "bun install --frozen-lockfile",
        Some(Manager::Bun),
    ),
    ("uv.lock", "uv sync", None),
    ("poetry.lock", "poetry install", None),
];

/// The parts of a clone, and the file that lists them.
#[derive(Default)]
struct Found {
    parts: BTreeMap<String, Part>,
    file: Option<&'static str>,
}

impl Found {
    /// Adds the part of `path` with `checks` (a part two files list gets both lists), listed by
    /// `file`.
    fn add(&mut self, file: &'static str, path: String, checks: Vec<Command>) {
        self.file.get_or_insert(file);
        let part = self.parts.entry(path.clone()).or_insert(Part {
            path,
            checks: Vec::new(),
            dev_server: None,
        });
        for check in checks {
            if !part.checks.contains(&check) {
                part.checks.push(check);
            }
        }
    }

    fn is_empty(&self) -> bool {
        self.parts.is_empty()
    }

    fn iter(&self) -> impl Iterator<Item = &Part> {
        self.parts.values()
    }

    /// The listing file and the parts in order of their folder; none without a part.
    fn into_listed(self) -> Option<(&'static str, Vec<Part>)> {
        let file = self.file?;
        Some((file, self.parts.into_values().collect()))
    }
}

/// A clone read for the detection.
struct Reading<'a> {
    paths: BTreeSet<&'a str>,
    texts: &'a BTreeMap<String, String>,
}

impl<'a> Reading<'a> {
    fn new(facts: &'a FileFacts) -> Self {
        Self {
            paths: facts.paths.iter().map(String::as_str).collect(),
            texts: &facts.texts,
        }
    }

    fn has(&self, path: &str) -> bool {
        self.paths.contains(path)
    }

    /// The text of `path`, when the clone lists it and the caller read it.
    fn text(&self, path: &str) -> Option<&'a str> {
        self.has(path)
            .then(|| self.texts.get(path).map(String::as_str))
            .flatten()
    }

    /// The package manager of the lock file; npm without one.
    fn manager(&self) -> Manager {
        LOCKS
            .iter()
            .find(|(file, _, manager)| manager.is_some() && self.has(file))
            .and_then(|(_, _, manager)| *manager)
            .or_else(|| self.has("pnpm-workspace.yaml").then_some(Manager::Pnpm))
            .or_else(|| {
                let package = self.text("package.json").and_then(Package::read)?;
                Manager::named(&package.manager?)
            })
            .unwrap_or(Manager::Npm)
    }

    /// The install the first lock file names, with that file.
    fn install(&self) -> Option<(&'static str, Command)> {
        let (file, command, _) = LOCKS.iter().find(|(file, _, _)| self.has(file))?;
        Some((file, Command::parse(command).ok()?))
    }

    /// The checks of the repository's root, each with the file it comes from. With parts, a
    /// cargo workspace's own `cargo` checks are the parts' (but a root that is a package keeps
    /// its own).
    fn root_checks(&self, manager: Manager, has_parts: bool) -> Vec<(&'static str, Command)> {
        let mut checks: Vec<(&'static str, String)> = Vec::new();
        if let Some(package) = self.text("package.json").and_then(Package::read) {
            for script in package.checks() {
                checks.push(("package.json", manager.run(script)));
            }
        }
        if self.has("Cargo.toml") && (!has_parts || self.root_is_package()) {
            checks.push(("Cargo.toml", "cargo test".to_owned()));
            if self.has_clippy_config("") {
                checks.push(("Cargo.toml", "cargo clippy -- -D warnings".to_owned()));
            }
        }
        if let Some(makefile) = self.text("Makefile") {
            for target in makefile_targets(makefile) {
                checks.push(("Makefile", format!("make {target}")));
            }
        }
        if self.text("pyproject.toml").is_some_and(|text| {
            text.lines()
                .any(|line| line.trim_start().starts_with("[tool.pytest"))
        }) {
            checks.push(("pyproject.toml", "pytest".to_owned()));
        }
        parsed_once(checks)
    }

    fn root_is_package(&self) -> bool {
        self.text("Cargo.toml")
            .and_then(cargo_table)
            .is_some_and(|table| table.contains_key("package"))
    }

    /// Whether the folder `dir` (empty for the root) holds a clippy config.
    fn has_clippy_config(&self, dir: &str) -> bool {
        let at = |name: &str| {
            if dir.is_empty() {
                name.to_owned()
            } else {
                format!("{dir}/{name}")
            }
        };
        self.has(&at("clippy.toml")) || self.has(&at(".clippy.toml"))
    }

    /// The folders that hold a file named `manifest`, but the root and a vendored one.
    fn folders_with(&self, manifest: &str) -> BTreeSet<&'a str> {
        let suffix = format!("/{manifest}");
        self.paths
            .iter()
            .filter(|path| !vendored(path))
            .filter_map(|path| path.strip_suffix(suffix.as_str()))
            .collect()
    }

    /// The parts: the JavaScript workspaces and the cargo members, over the clone's folders.
    fn parts(&self, manager: Manager) -> Found {
        let mut found = Found::default();
        self.script_parts(manager, &mut found);
        self.cargo_parts(&mut found);
        found
    }

    fn script_parts(&self, manager: Manager, found: &mut Found) {
        let (file, patterns): (&'static str, Vec<String>) = match self
            .text("pnpm-workspace.yaml")
            .map(workspace_globs_of_pnpm)
            .filter(|globs| !globs.is_empty())
        {
            Some(globs) => ("pnpm-workspace.yaml", globs),
            None => (
                "package.json",
                self.text("package.json")
                    .and_then(Package::read)
                    .map(|package| package.workspaces)
                    .unwrap_or_default(),
            ),
        };
        for dir in expand(&patterns, &[], &self.folders_with("package.json")) {
            let package = self
                .text(&format!("{dir}/package.json"))
                .and_then(Package::read);
            let checks = package.as_ref().map_or_else(Vec::new, |package| {
                let name = package.name.as_deref();
                let commands = package
                    .checks()
                    .filter_map(|script| manager.run_in(script, name, dir))
                    .map(|text| (file, text))
                    .collect();
                parsed_once(commands)
                    .into_iter()
                    .map(|(_, command)| command)
                    .collect()
            });
            found.add(file, dir.to_owned(), checks);
        }
    }

    fn cargo_parts(&self, found: &mut Found) {
        let Some(workspace) = self
            .text("Cargo.toml")
            .and_then(cargo_table)
            .and_then(|table| {
                table
                    .get("workspace")
                    .and_then(toml::Value::as_table)
                    .cloned()
            })
        else {
            return;
        };
        let members = strings_of(workspace.get("members"));
        let exclude = strings_of(workspace.get("exclude"));
        for dir in expand(&members, &exclude, &self.folders_with("Cargo.toml")) {
            let name = self
                .text(&format!("{dir}/Cargo.toml"))
                .and_then(cargo_table)
                .and_then(|table| {
                    table
                        .get("package")?
                        .get("name")?
                        .as_str()
                        .map(str::to_owned)
                });
            let mut commands = Vec::new();
            if let Some(name) = name.filter(|name| !has_space(name)) {
                commands.push(("Cargo.toml", format!("cargo test -p {name}")));
                if self.has_clippy_config("") || self.has_clippy_config(dir) {
                    commands.push((
                        "Cargo.toml",
                        format!("cargo clippy -p {name} -- -D warnings"),
                    ));
                }
            }
            let checks = parsed_once(commands)
                .into_iter()
                .map(|(_, command)| command)
                .collect();
            found.add("Cargo.toml", dir.to_owned(), checks);
        }
    }
}

/// The commands of `texts` that [`Command::parse`] accepts, each once, in order. One it
/// refuses is skipped.
fn parsed_once(texts: Vec<(&'static str, String)>) -> Vec<(&'static str, Command)> {
    let mut commands: Vec<(&'static str, Command)> = Vec::new();
    for (file, text) in texts {
        if let Ok(command) = Command::parse(&text)
            && !commands.iter().any(|(_, known)| *known == command)
        {
            commands.push((file, command));
        }
    }
    commands
}

/// What the detection reads of a `package.json`.
struct Package {
    name: Option<String>,
    manager: Option<String>,
    scripts: BTreeMap<String, String>,
    workspaces: Vec<String>,
}

impl Package {
    fn read(text: &str) -> Option<Self> {
        let json: serde_json::Value = serde_json::from_str(text).ok()?;
        let strings = |value: Option<&serde_json::Value>| -> Vec<String> {
            value
                .and_then(serde_json::Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|item| item.as_str().map(str::to_owned))
                .collect()
        };
        // `workspaces` is a list, or `{"packages": [..]}`.
        let workspaces = match json.get("workspaces") {
            Some(serde_json::Value::Object(object)) => strings(object.get("packages")),
            other => strings(other),
        };
        let text = |key: &str| {
            json.get(key)
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned)
        };
        Some(Self {
            name: text("name"),
            manager: text("packageManager"),
            scripts: json
                .get("scripts")
                .and_then(serde_json::Value::as_object)
                .into_iter()
                .flatten()
                .filter_map(|(name, body)| Some((name.clone(), body.as_str()?.to_owned())))
                .collect(),
            workspaces,
        })
    }

    /// The names of the check scripts the package has, in [`CHECK_SCRIPTS`]'s order. The
    /// script `npm init` writes (`echo "Error: no test specified"`) is no test.
    fn checks(&self) -> impl Iterator<Item = &'static str> + '_ {
        CHECK_SCRIPTS.into_iter().filter(|name| {
            self.scripts
                .get(*name)
                .is_some_and(|body| !body.contains("no test specified"))
        })
    }
}

fn cargo_table(text: &str) -> Option<toml::Table> {
    text.parse().ok()
}

fn strings_of(value: Option<&toml::Value>) -> Vec<String> {
    value
        .and_then(toml::Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|item| item.as_str().map(str::to_owned))
        .collect()
}

/// The check targets of a Makefile, in [`CHECK_TARGETS`]'s order: a target named at the start of
/// a line, alone or in a list (`lint check: deps`), not an assignment, a comment or a recipe.
fn makefile_targets(text: &str) -> Vec<&'static str> {
    let named: BTreeSet<&str> = text
        .lines()
        .filter(|line| !line.starts_with(['\t', '#', '.']))
        .filter_map(|line| {
            let (names, rest) = line.split_once(':')?;
            // `name := value` and `name ::= value` assign; `name:: rule` is a double-colon rule.
            if rest.starts_with('=') || rest.starts_with(":=") || names.contains('=') {
                return None;
            }
            Some(names)
        })
        .flat_map(str::split_whitespace)
        .collect();
    CHECK_TARGETS
        .into_iter()
        .filter(|target| named.contains(target))
        .collect()
}

/// The `packages:` list of a `pnpm-workspace.yaml`: the one key the detection reads, without a
/// YAML crate (the engine has none). A block list (`- a`) or a one-line list (`[a, b]`), each
/// item with optional quotes and a trailing comment; it ends at the next top-level key.
fn workspace_globs_of_pnpm(text: &str) -> Vec<String> {
    let mut lines = text.lines().map(without_comment);
    let Some(rest) = lines.find_map(|line| line.strip_prefix("packages:")) else {
        return Vec::new();
    };
    let rest = rest.trim();
    if let Some(list) = rest.strip_prefix('[') {
        return list
            .trim_end_matches(']')
            .split(',')
            .map(unquoted)
            .filter(|item| !item.is_empty())
            .map(str::to_owned)
            .collect();
    }
    let mut globs = Vec::new();
    for line in lines {
        let item = line.trim();
        if item.is_empty() {
            continue;
        }
        if !line.starts_with([' ', '\t', '-']) {
            break;
        }
        if let Some(item) = item.strip_prefix('-') {
            globs.push(unquoted(item).to_owned());
        }
    }
    globs
}

/// `line` up to a ` #` comment (a quoted `#` is not met in a workspace glob).
fn without_comment(line: &str) -> &str {
    let at = if line.starts_with('#') {
        Some(0)
    } else {
        line.find(" #")
    };
    at.map_or(line, |at| &line[..at]).trim_end()
}

fn unquoted(item: &str) -> &str {
    item.trim().trim_matches(['"', '\''])
}

/// The folders of `candidates` some include pattern matches and no exclude does. A pattern
/// that starts with `!` excludes.
fn expand<'a>(
    patterns: &[String],
    exclude: &[String],
    candidates: &BTreeSet<&'a str>,
) -> Vec<&'a str> {
    let (negated, included): (Vec<&String>, Vec<&String>) = patterns
        .iter()
        .partition(|pattern| pattern.starts_with('!'));
    let excluded: Vec<&str> = negated
        .iter()
        .map(|pattern| &pattern[1..])
        .chain(exclude.iter().map(String::as_str))
        .collect();
    candidates
        .iter()
        .copied()
        .filter(|dir| included.iter().any(|pattern| glob_matches(pattern, dir)))
        .filter(|dir| !excluded.iter().any(|pattern| glob_matches(pattern, dir)))
        .collect()
}

/// Whether the folder `dir` matches the workspace glob `pattern`: `/`-separated segments, `*`
/// matches within a segment, a `**` segment matches any number of segments (none too).
fn glob_matches(pattern: &str, dir: &str) -> bool {
    let pattern: Vec<&str> = pattern
        .trim_start_matches("./")
        .trim_end_matches('/')
        .split('/')
        .collect();
    let dir: Vec<&str> = dir.split('/').collect();
    segments_match(&pattern, &dir)
}

fn segments_match(pattern: &[&str], dir: &[&str]) -> bool {
    match pattern.split_first() {
        None => dir.is_empty(),
        Some((&"**", rest)) => (0..=dir.len()).any(|skip| segments_match(rest, &dir[skip..])),
        Some((&segment, rest)) => dir.split_first().is_some_and(|(&name, tail)| {
            segment_matches(segment, name) && segments_match(rest, tail)
        }),
    }
}

fn segment_matches(pattern: &str, name: &str) -> bool {
    match pattern.split_once('*') {
        None => pattern == name,
        Some((head, tail)) => name.strip_prefix(head).is_some_and(|rest| {
            (0..=rest.len())
                .filter(|&at| rest.is_char_boundary(at))
                .any(|at| segment_matches(tail, &rest[at..]))
        }),
    }
}

fn has_space(text: &str) -> bool {
    text.contains(char::is_whitespace)
}

fn is_manifest(path: &str) -> bool {
    path.ends_with("/package.json") || path.ends_with("/Cargo.toml")
}

fn depth(path: &str) -> usize {
    path.matches('/').count()
}

fn vendored(path: &str) -> bool {
    path.split('/').any(|part| part == "node_modules")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Deserialize;
    use serde_json::Value;

    #[derive(Deserialize)]
    struct Case {
        name: String,
        paths: Vec<String>,
        texts: BTreeMap<String, String>,
        proposal: SetupProposal,
        gaps: Vec<String>,
    }

    fn cases() -> Vec<Case> {
        let fixture: Value =
            serde_json::from_str(include_str!("../../../fixtures/setup-cases.json")).unwrap();
        serde_json::from_value(fixture["cases"].clone()).unwrap()
    }

    fn facts(case: &Case) -> FileFacts {
        FileFacts {
            paths: case.paths.clone(),
            texts: case.texts.clone(),
        }
    }

    fn gap_word(gap: &Gap) -> String {
        match gap {
            Gap::DevServer => "devServer".to_owned(),
            Gap::Checks => "checks".to_owned(),
            Gap::PartDevServer(path) => format!("partDevServer:{path}"),
        }
    }

    /// Runs the named golden case: the proposal and the gaps.
    fn golden(name: &str) {
        let all = cases();
        let case = all.iter().find(|case| case.name == name).unwrap();
        let proposal = detect(&facts(case));
        assert_eq!(proposal, case.proposal, "{name}");
        let gaps: Vec<String> = gaps(&proposal).iter().map(gap_word).collect();
        assert_eq!(gaps, case.gaps, "{name}: gaps");
    }

    #[test]
    fn every_golden_case_holds() {
        let all = cases();
        assert!(all.len() >= 10);
        for case in &all {
            let proposal = detect(&facts(case));
            assert_eq!(proposal, case.proposal, "{}", case.name);
            let gaps: Vec<String> = gaps(&proposal).iter().map(gap_word).collect();
            assert_eq!(gaps, case.gaps, "{}: gaps", case.name);
        }
    }

    #[test]
    fn a_pnpm_repository() {
        golden("a_pnpm_repository");
    }

    #[test]
    fn an_npm_repository_with_no_lock_file() {
        golden("an_npm_repository_with_no_lock_file");
    }

    #[test]
    fn a_cargo_workspace_has_parts() {
        golden("a_cargo_workspace_has_parts");
    }

    #[test]
    fn a_pnpm_monorepo_has_parts_with_filtered_checks() {
        golden("a_pnpm_monorepo_has_parts_with_filtered_checks");
    }

    #[test]
    fn a_repository_with_no_tests_says_so() {
        golden("a_repository_with_no_tests_says_so");
        let all = cases();
        let case = all
            .iter()
            .find(|case| case.name == "a_repository_with_no_tests_says_so")
            .unwrap();
        let proposal = detect(&facts(case));
        assert!(proposal.no_tests);
        assert_eq!(proposal.setup.checks, Some(Vec::new()));
    }

    #[test]
    fn a_makefile_gives_its_targets() {
        golden("a_makefile_gives_its_targets");
    }

    /// Fix round 1: a part runs through its own manager, not npm's `-w` (npm reads no
    /// `pnpm-workspace.yaml`).
    #[test]
    fn a_part_runs_through_its_own_manager() {
        for name in [
            "a_pnpm_workspace_with_no_lock_file",
            "a_yarn_workspace",
            "a_bun_workspace",
            "the_package_manager_field_names_the_manager_with_no_lock_file",
            "a_lock_file_wins_over_the_package_manager_field",
        ] {
            golden(name);
        }
    }

    #[test]
    fn a_part_command_with_whitespace_is_skipped() {
        golden("whitespace_in_a_part_command_skips_it");
        golden("whitespace_in_a_pnpm_name_skips_the_command");
    }

    #[test]
    fn the_gaps_name_the_dev_server_and_missing_checks() {
        golden("a_repository_with_no_tests_says_so");
        golden("a_cargo_workspace_has_parts");
        // A part's gap is its dev server, never its checks.
        let proposal = SetupProposal {
            setup: RepoSetup {
                checks: Some(vec![Command::parse("npm run test").unwrap()]),
                parts: Some(vec![Part {
                    path: "apps/web".to_owned(),
                    checks: Vec::new(),
                    dev_server: None,
                }]),
                ..RepoSetup::default()
            },
            ..SetupProposal::default()
        };
        assert_eq!(
            gaps(&proposal),
            [Gap::DevServer, Gap::PartDevServer("apps/web".to_owned())]
        );
    }

    /// The deferred finding of Task 1: a row with no listed source silently reads `proposed`.
    /// Every row a case sets has its source listed, no source names a row that is not set, and
    /// no proposal sets `cleared`.
    #[test]
    fn every_row_set_has_its_source_and_nothing_is_cleared() {
        for case in cases() {
            let proposal = detect(&facts(&case));
            assert!(proposal.setup.cleared.is_empty(), "{}", case.name);
            let rows = serde_json::to_value(&proposal.setup).unwrap();
            let set: BTreeSet<String> = rows
                .as_object()
                .unwrap()
                .iter()
                .filter(|(_, value)| !value.is_null())
                .map(|(row, _)| row.clone())
                .collect();
            let listed: BTreeSet<String> = proposal
                .sources
                .keys()
                .map(|row| row.name().to_owned())
                .collect();
            assert_eq!(set, listed, "{}", case.name);
        }
    }

    #[test]
    fn the_files_to_read_are_the_root_files_and_the_candidate_manifests() {
        let paths: Vec<String> = [
            "package.json",
            "Cargo.lock",
            "Makefile",
            "apps/web/package.json",
            "crates/a/Cargo.toml",
            "a/b/c/d/package.json",
            "apps/web/node_modules/x/package.json",
            "docs/CODEOWNERS",
            "src/package.json.bak",
        ]
        .map(str::to_owned)
        .to_vec();
        assert_eq!(
            files_to_read(&paths),
            [
                "package.json",
                "Makefile",
                "apps/web/package.json",
                "crates/a/Cargo.toml"
            ]
        );
    }

    #[test]
    fn a_text_of_a_file_the_clone_does_not_list_is_ignored() {
        let facts = FileFacts {
            paths: vec!["README.md".to_owned()],
            texts: BTreeMap::from([(
                "package.json".to_owned(),
                r#"{"scripts": {"test": "x"}}"#.to_owned(),
            )]),
        };
        assert!(detect(&facts).no_tests);
    }

    #[test]
    fn a_manifest_that_does_not_parse_gives_no_parts_and_no_package_checks() {
        let facts = FileFacts {
            paths: vec!["package.json".to_owned(), "Cargo.toml".to_owned()],
            texts: BTreeMap::from([
                ("package.json".to_owned(), "{ not json".to_owned()),
                ("Cargo.toml".to_owned(), "[workspace".to_owned()),
            ]),
        };
        let proposal = detect(&facts);
        assert_eq!(proposal.setup.parts, None);
        assert!(!proposal.sources.contains_key(&SetupRow::Parts));
        // Only the file's presence is read: `Cargo.toml` still means `cargo test`, and the
        // broken `package.json` gives no script.
        assert_eq!(
            proposal.setup.checks,
            Some(vec![Command::parse("cargo test").unwrap()])
        );
        assert_eq!(
            proposal.sources.get(&SetupRow::Checks),
            Some(&found("Cargo.toml"))
        );
        assert!(!proposal.no_tests);
    }

    /// P2 Task 5: the install and each check are proposed allow list entries, exact and not
    /// granted (PROPOSED), so they grant nothing until the user ticks them; a repository with
    /// neither proposes no row.
    #[test]
    fn detection_proposes_install_and_checks_ungranted() {
        let all = cases();
        let pnpm = all
            .iter()
            .find(|case| case.name == "a_pnpm_repository")
            .unwrap();
        let proposal = detect(&facts(pnpm));
        let entries: Vec<(String, AllowMatch, bool, AllowSource)> = proposal
            .setup
            .allow_list
            .iter()
            .flatten()
            .map(|entry| {
                (
                    entry.text.clone(),
                    entry.match_,
                    entry.granted,
                    entry.source,
                )
            })
            .collect();
        let proposed = |text: &str| {
            (
                text.to_owned(),
                AllowMatch::Exact,
                false,
                AllowSource::Proposed,
            )
        };
        assert_eq!(
            entries,
            [
                proposed("pnpm install --frozen-lockfile"),
                proposed("pnpm run lint"),
                proposed("pnpm run test"),
            ]
        );
        assert_eq!(
            proposal.sources.get(&SetupRow::AllowList),
            Some(&SetupSource::Proposed)
        );
        let none = detect(&FileFacts::default());
        assert_eq!(none.setup.allow_list, None);
        assert!(!none.sources.contains_key(&SetupRow::AllowList));
    }

    #[test]
    fn the_pnpm_packages_list_reads_block_and_flow_forms() {
        let block = "packages:\n  - 'a/*'\n  - \"b\" # why\n\n  # note\n  - c/**\nother:\n  - d\n";
        assert_eq!(workspace_globs_of_pnpm(block), ["a/*", "b", "c/**"]);
        assert_eq!(
            workspace_globs_of_pnpm("packages: ['a/*', \"b\"]\ncatalog:\n  x: 1\n"),
            ["a/*", "b"]
        );
        assert_eq!(workspace_globs_of_pnpm("packages:\n- a\n- b\n"), ["a", "b"]);
        assert_eq!(
            workspace_globs_of_pnpm("catalog:\n  x: 1\n"),
            Vec::<String>::new()
        );
        assert_eq!(workspace_globs_of_pnpm(""), Vec::<String>::new());
    }

    #[test]
    fn a_glob_matches_whole_folders() {
        for (pattern, dir, yes) in [
            ("packages/*", "packages/a", true),
            ("packages/*", "packages/a/b", false),
            ("packages/*", "packages", false),
            ("packages/**", "packages/a/b", true),
            ("**/ui", "apps/x/ui", true),
            ("./apps/", "apps", true),
            ("apps/web-*", "apps/web-admin", true),
            ("apps/web-*", "apps/api", false),
            ("tools/z", "tools/z", true),
            ("tools/z", "tools/zz", false),
        ] {
            assert_eq!(glob_matches(pattern, dir), yes, "{pattern} {dir}");
        }
    }
}
