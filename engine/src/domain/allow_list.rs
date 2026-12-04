//! The permission mode and the allow list of a repository's agents (user-flow spec §5.5
//! PERMISSION, board 3.11; Decisions D9, D11; facts F2, F7, F9): what every argv that starts or
//! resumes a session passes, `--permission-mode <mode_flag>` and the `permissions.allow` rules
//! of its `--settings` ([`SessionPermissions`]).
//!
//! - **The mode.** Safe auto is `--permission-mode auto` (the agent tool's own check); Ask for
//!   every command is `acceptEdits` (F7: file edits go through, any other command is held).
//! - **The rules.** Each granted entry is `Bash(<text>)` (exact) or `Bash(<text>:*)` (prefix,
//!   F2); an entry not granted gives none. The deny rules (`cli_agent::SESSION_DENY`) stay
//!   beside them and win over any entry (F2).
//! - **The baseline** (D11, F9: Ask holds a Worker's normal `git add`, `git commit` and its
//!   checks; Ruling R24). In Ask mode it is derived on each read from the Setup, whatever the
//!   list's source: the local git commands as prefixes and the Setup's install and each check,
//!   exact, each entry `baseline`, before the other entries. The list stores only what the user
//!   decided: a baseline entry the user removed is stored unticked with source `baseline` (it
//!   shows unticked, grants nothing, and stays removed across a mode switch); a stored
//!   `baseline` entry never grants by itself (a stale one, of a check since changed, is not
//!   shown in Ask; in Safe auto none grants). An entry of the user's equal to a baseline one is
//!   folded into it, listed once (Ruling R-P1), and ticks it.
//! - **An entry** is one line, not empty, with no `*` (a wildcard would grant more than the
//!   user saw, F1), no end on `&&`, `||`, `;` or `|` ([`valid_entry`], Ruling R13) and no
//!   command runner or interpreter word in a prefix (`bash`, `env sh`, `node x.js`:
//!   [`AllowError::Runner`], Ruling R7; the same words in an exact entry are fine). A
//!   prefix grants no second command joined by `&&`, `;` or `|` (F9): the agent tool checks
//!   each part.
//!
//! Pure: the Run reads the Setup and passes the [`SessionPermissions`] to the argv.

use thiserror::Error;

use super::cli_agent::AgentHooks;
use super::repo_setup::{AllowEntry, AllowMatch, AllowSource, PermissionMode, ResolvedSetup};
use super::setup_detect::proposed_entries;

/// The local git commands Ask mode grants by themselves (D11), each a prefix. Push is not
/// one: the session's deny rules hold it.
const BASELINE_GIT: [&str; 9] = [
    "git status",
    "git diff",
    "git log",
    "git show",
    "git add",
    "git commit",
    "git restore",
    "git stash",
    "git rev-parse",
];

/// The shell operators an entry may not end on: a cut there grants nothing a user meant
/// (Ruling R13).
const TRAILING_OPERATORS: [&str; 4] = ["&&", "||", ";", "|"];

/// Why a text is no allow list entry.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum AllowError {
    /// The text has no word.
    #[error("an entry is not empty")]
    Empty,
    /// The text holds a line break.
    #[error("an entry is one line")]
    LineBreak,
    /// The text holds `*`, a wildcard to the agent tool.
    #[error("an entry has no wildcard")]
    Star,
    /// The text ends on a shell operator.
    #[error("an entry does not end on `{0}`")]
    EndsOnOperator(&'static str),
    /// An Always entry is not the held command, nor that command cut at a word boundary
    /// (`held_call::always_entry`, D6): it would grant what the user did not see.
    #[error("an entry is the held command or its first words")]
    NotAWordPrefix,
    /// An Always prefix whose first word is an assignment or a builtin that changes the shell
    /// (`held_call`, Ruling R59): `Bash(X=1:*)` would grant every command.
    #[error("a prefix entry may not start with an assignment or a shell builtin")]
    ChangesTheShell,
    /// A prefix entry with a command runner or interpreter word (`bash`, `env sh`, `node x.js`;
    /// P3 Task 10, D15, Ruling R7): it would grant every command the runner starts. The same
    /// text as an exact entry is allowed.
    #[error("a prefix entry may not hold a command runner or an interpreter")]
    Runner,
}

/// The command runners and interpreters (P3 Task 10, D15, Ruling R7): each starts any command,
/// so a prefix entry that holds one of these words (`Bash(bash:*)`, `Bash(env sh:*)`) grants
/// every command the runner starts.
const RUNNERS: [&str; 30] = [
    "bash", "sh", "zsh", "dash", "ksh", "fish", "env", "time", "nice", "nohup", "xargs", "sudo",
    "su", "doas", "setsid", "busybox", "ssh", "watch", "timeout", "stdbuf", "command", "builtin",
    "exec", "eval", "node", "python", "python3", "perl", "ruby", "npx",
];

/// Whether `text` may be an allow list entry of kind `match_`: one line, not empty, no `*`, no
/// end on `&&`, `||`, `;` or `|` (after trimming), and, for a prefix, no runner word
/// ([`names_a_runner`], Ruling R7). An exact entry grants only that one command, so a runner
/// in it is safe.
///
/// # Errors
///
/// Why it may not.
pub fn valid_entry(text: &str, match_: AllowMatch) -> Result<(), AllowError> {
    let trimmed = text.trim();
    if trimmed.contains(['\n', '\r']) {
        return Err(AllowError::LineBreak);
    }
    if trimmed.is_empty() {
        return Err(AllowError::Empty);
    }
    if trimmed.contains('*') {
        return Err(AllowError::Star);
    }
    if let Some(operator) = TRAILING_OPERATORS
        .into_iter()
        .find(|operator| trimmed.ends_with(operator))
    {
        return Err(AllowError::EndsOnOperator(operator));
    }
    if match_ == AllowMatch::Prefix && names_a_runner(trimmed) {
        return Err(AllowError::Runner);
    }
    Ok(())
}

/// Whether any word of `text` is one of [`RUNNERS`] (Ruling R7). A word is read as the shell
/// reads a program: its surrounding quotes stripped, its basename taken, lower-cased, and a
/// trailing `.exe` stripped (`"/bin/bash"`, `BASH`, `bash.exe`). Every word counts, not only
/// the first: `env sh`, `sudo bash` and `timeout 5 bash` start a shell too. The engine cannot
/// know which words a runner takes as a program, so it refuses when it cannot tell: a refusal
/// costs one more card, never a grant.
fn names_a_runner(text: &str) -> bool {
    text.split_whitespace().any(|word| {
        let word = word.trim_matches(['"', '\'']);
        let base = word.rsplit('/').next().unwrap_or(word).to_ascii_lowercase();
        let base = base.strip_suffix(".exe").unwrap_or(&base);
        RUNNERS.contains(&base)
    })
}

/// The `--permission-mode` word of `mode`: Safe auto is `auto`, Ask is `acceptEdits` (F7).
#[must_use]
pub fn mode_flag(mode: PermissionMode) -> &'static str {
    match mode {
        PermissionMode::SafeAuto => "auto",
        PermissionMode::Ask => "acceptEdits",
    }
}

/// The baseline of `setup` (D11): the local git commands, each a prefix, then the Setup's
/// install and each of its checks, exact; each granted, its source `baseline`.
#[must_use]
pub fn baseline(setup: &ResolvedSetup) -> Vec<AllowEntry> {
    let entry = |text: String, match_: AllowMatch| {
        AllowEntry::new(text, match_, true, AllowSource::Baseline)
    };
    BASELINE_GIT
        .into_iter()
        .map(|text| entry(text.to_owned(), AllowMatch::Prefix))
        .chain(
            proposed_entries(setup.install.value.as_ref(), &setup.checks.value)
                .into_iter()
                .map(|proposed| entry(proposed.text, AllowMatch::Exact)),
        )
        .collect()
}

/// The allow list of `setup` as it is shown and granted (Ruling R24). In Safe auto, the stored
/// list as it is. In Ask, the [`baseline`] derived now, each entry unticked when the list
/// stores it removed (unticked, `baseline`) and no entry of the user's equal to it is ticked;
/// then each stored entry that is neither `baseline` nor equal to a baseline entry (R-P1). The
/// same list again gives itself.
#[must_use]
pub fn shown(setup: &ResolvedSetup) -> Vec<AllowEntry> {
    let list = &setup.allow_list.value;
    if setup.permission_mode.value != PermissionMode::Ask {
        return list.clone();
    }
    let base: Vec<AllowEntry> = baseline(setup)
        .into_iter()
        .map(|mut own| {
            let removed = list.iter().any(|entry| {
                entry.source == AllowSource::Baseline && !entry.granted && entry.same_command(&own)
            });
            let ticked_here = list.iter().any(|entry| {
                entry.source != AllowSource::Baseline && entry.granted && entry.same_command(&own)
            });
            own.granted = !removed || ticked_here;
            own
        })
        .collect();
    let listed: Vec<AllowEntry> = list
        .iter()
        .filter(|entry| {
            entry.source != AllowSource::Baseline && !base.iter().any(|own| own.same_command(entry))
        })
        .cloned()
        .collect();
    base.into_iter().chain(listed).collect()
}

/// The `permissions.allow` rules of `setup`'s agents: each granted entry of the [`shown`]
/// list as `Bash(<text>)` (exact) or `Bash(<text>:*)` (prefix). An entry not granted gives
/// none, nor one [`valid_entry`] refuses, nor a stored `baseline` one: only the baseline Ask
/// derives grants.
#[must_use]
pub fn rules_of(setup: &ResolvedSetup) -> Vec<String> {
    let ask = setup.permission_mode.value == PermissionMode::Ask;
    shown(setup)
        .iter()
        .filter(|entry| entry.granted && (ask || entry.source != AllowSource::Baseline))
        .filter(|entry| valid_entry(&entry.text, entry.match_).is_ok())
        .map(rule_of)
        .collect()
}

/// The rule of one entry.
fn rule_of(entry: &AllowEntry) -> String {
    let text = entry.text.trim();
    match entry.match_ {
        AllowMatch::Exact => format!("Bash({text})"),
        AllowMatch::Prefix => format!("Bash({text}:*)"),
    }
}

/// What every argv that starts or resumes a session passes of its repository's permissions:
/// `--permission-mode <mode_flag>`, the `permissions.allow` rules of its `--settings` and the
/// deny rules its role adds to the session lock's (a Brainstorm session's, D7, C1); and,
/// beside them, whether the agent tool's own hooks may run in it (the machine's setting,
/// issue #107: [`SessionPermissions::with_hooks`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionPermissions {
    /// The permission mode.
    pub mode: PermissionMode,
    /// The allow rules, `Bash(…)`.
    pub rules: Vec<String>,
    /// The deny rules beside the session lock's (`brainstorm::SESSION_DENY`); empty for any
    /// other session.
    pub deny: Vec<String>,
    /// Whether the agent tool's hooks run in the session (`--settings`' `disableAllHooks`);
    /// off unless the machine's setting turns them on.
    pub hooks: AgentHooks,
}

impl SessionPermissions {
    /// The permissions of `setup`: its mode and [`rules_of`] it, no deny of a role.
    #[must_use]
    pub fn of(setup: &ResolvedSetup) -> Self {
        Self {
            mode: setup.permission_mode.value,
            rules: rules_of(setup),
            deny: Vec::new(),
            hooks: AgentHooks::Off,
        }
    }

    /// These permissions with the agent tool's hooks as the machine's setting says (issue
    /// #107, `inbox::agent_hooks`).
    #[must_use]
    pub fn with_hooks(self, hooks: AgentHooks) -> Self {
        Self { hooks, ..self }
    }

    /// The permissions of `setup` for a session of `role` (none: an Item's own Worker): a
    /// Brainstorm session denies `Edit`, `Write` and `NotebookEdit` (D7, C1). Every start and
    /// every resume of a session takes this, so a resume keeps the deny.
    #[must_use]
    pub fn of_session(setup: &ResolvedSetup, role: Option<super::worker::Role>) -> Self {
        let mut permissions = Self::of(setup);
        if role == Some(super::worker::Role::Brainstorm) {
            permissions.deny = super::brainstorm::SESSION_DENY
                .iter()
                .map(|rule| (*rule).to_owned())
                .collect();
        }
        permissions
    }
}

impl Default for SessionPermissions {
    /// The built-in defaults' permissions: Safe auto, no rule.
    fn default() -> Self {
        Self::of(&ResolvedSetup::defaults())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::repo_setup::{Command, SetupSource, Shown};

    fn entry(text: &str, match_: AllowMatch, granted: bool, source: AllowSource) -> AllowEntry {
        AllowEntry::new(text.to_owned(), match_, granted, source)
    }

    /// A baseline entry the user removed: stored unticked, `baseline`.
    fn removed(text: &str, match_: AllowMatch) -> AllowEntry {
        entry(text, match_, false, AllowSource::Baseline)
    }

    /// The rules of the Ask baseline of [`setup`]: the git commands, `npm ci`, `npm test`.
    fn baseline_rules() -> Vec<String> {
        let mut rules: Vec<String> = GIT_RULES.map(str::to_owned).into();
        rules.extend(["Bash(npm ci)", "Bash(npm test)"].map(str::to_owned));
        rules
    }

    fn set_here(value: Vec<AllowEntry>) -> Shown<Vec<AllowEntry>> {
        Shown {
            value,
            source: SetupSource::SetHere,
        }
    }

    /// A Setup in `mode` with the install `npm ci`, the check `npm test`, and `list` (its
    /// source `source`).
    fn setup(mode: PermissionMode, list: Vec<AllowEntry>, source: SetupSource) -> ResolvedSetup {
        let mut setup = ResolvedSetup::defaults();
        setup.permission_mode.value = mode;
        setup.install.value = Some(Command::parse("npm ci").unwrap());
        setup.checks.value = vec![Command::parse("npm test").unwrap()];
        setup.allow_list = Shown {
            value: list,
            source,
        };
        setup
    }

    const GIT_RULES: [&str; 9] = [
        "Bash(git status:*)",
        "Bash(git diff:*)",
        "Bash(git log:*)",
        "Bash(git show:*)",
        "Bash(git add:*)",
        "Bash(git commit:*)",
        "Bash(git restore:*)",
        "Bash(git stash:*)",
        "Bash(git rev-parse:*)",
    ];

    /// D9, D11, F7, F9: Ask is `acceptEdits`, and its rules are the git baseline, then the
    /// install and the check, exact, then the user's granted entries.
    #[test]
    fn ask_mode_is_accept_edits_and_adds_the_baseline() {
        assert_eq!(mode_flag(PermissionMode::Ask), "acceptEdits");
        let lint = entry(
            "npm run lint",
            AllowMatch::Prefix,
            true,
            AllowSource::SetHere,
        );
        let ask = setup(
            PermissionMode::Ask,
            vec![lint.clone()],
            SetupSource::Proposed,
        );
        let mut rules = baseline_rules();
        rules.push("Bash(npm run lint:*)".to_owned());
        assert_eq!(rules_of(&ask), rules);
        let shown = shown(&ask);
        assert!(
            shown[..11]
                .iter()
                .all(|entry| entry.source == AllowSource::Baseline && entry.granted),
            "{shown:?}"
        );
        assert_eq!(shown[11], lint);
        assert_eq!(SessionPermissions::of(&ask).mode, PermissionMode::Ask);
    }

    /// Safe auto is `auto`: no baseline entry shows or grants, only the user's own.
    #[test]
    fn safe_auto_adds_no_baseline() {
        assert_eq!(mode_flag(PermissionMode::SafeAuto), "auto");
        let auto = setup(PermissionMode::SafeAuto, Vec::new(), SetupSource::Default);
        assert_eq!(rules_of(&auto), Vec::<String>::new());
        assert_eq!(shown(&auto), Vec::new());
        // A list written in Ask mode keeps its baseline entries; Safe auto grants none of them
        // (and the user's own entry still grants).
        let written = setup(
            PermissionMode::SafeAuto,
            vec![
                entry("git add", AllowMatch::Prefix, true, AllowSource::Baseline),
                entry("make lint", AllowMatch::Exact, true, AllowSource::SetHere),
            ],
            SetupSource::SetHere,
        );
        assert_eq!(rules_of(&written), ["Bash(make lint)"]);
        assert_eq!(
            SessionPermissions::default(),
            SessionPermissions {
                mode: PermissionMode::SafeAuto,
                rules: Vec::new(),
                deny: Vec::new(),
                hooks: AgentHooks::Off,
            }
        );
    }

    /// Ruling R24: a list set here in Safe auto (the user's own entry), then Ask chosen: the
    /// baseline is derived all the same, before the entry.
    #[test]
    fn ask_chosen_after_a_list_set_here_still_grants_the_baseline() {
        let lint = entry(
            "npm run lint",
            AllowMatch::Prefix,
            true,
            AllowSource::SetHere,
        );
        let ask = setup(PermissionMode::Ask, vec![lint], SetupSource::SetHere);
        let mut rules = baseline_rules();
        rules.push("Bash(npm run lint:*)".to_owned());
        assert_eq!(rules_of(&ask), rules);
    }

    /// Ruling R24: the baseline follows the Setup's checks; a stored baseline entry of a check
    /// since changed is not shown and grants nothing.
    #[test]
    fn a_changed_check_updates_the_baseline() {
        let stale = entry("npm test", AllowMatch::Exact, true, AllowSource::Baseline);
        let mut ask = setup(PermissionMode::Ask, vec![stale], SetupSource::SetHere);
        ask.checks.value = vec![Command::parse("npm run test:unit").unwrap()];
        let rules = rules_of(&ask);
        assert!(
            rules.contains(&"Bash(npm run test:unit)".to_owned()),
            "{rules:?}"
        );
        assert!(!rules.contains(&"Bash(npm test)".to_owned()), "{rules:?}");
        assert!(!shown(&ask).iter().any(|entry| entry.text == "npm test"));
    }

    /// Ruling R24: a removed baseline entry (stored unticked, `baseline`) shows unticked,
    /// grants nothing, and stays removed after a switch to Safe auto and back.
    #[test]
    fn a_removed_baseline_entry_stays_removed_and_grants_nothing() {
        let list = vec![removed("git add", AllowMatch::Prefix)];
        let ask = setup(PermissionMode::Ask, list.clone(), SetupSource::SetHere);
        let rules = rules_of(&ask);
        assert!(!rules.contains(&"Bash(git add:*)".to_owned()), "{rules:?}");
        assert!(
            rules.contains(&"Bash(git commit:*)".to_owned()),
            "{rules:?}"
        );
        let shown = shown(&ask);
        let add: Vec<&AllowEntry> = shown
            .iter()
            .filter(|entry| entry.text == "git add")
            .collect();
        assert_eq!(
            add,
            [&removed("git add", AllowMatch::Prefix)],
            "listed once, unticked"
        );
        // Safe auto keeps the stored list; Ask again still has it removed.
        let auto = setup(PermissionMode::SafeAuto, list, SetupSource::SetHere);
        assert_eq!(rules_of(&auto), Vec::<String>::new());
        let back = setup(
            PermissionMode::Ask,
            super::shown(&auto),
            SetupSource::SetHere,
        );
        assert!(!rules_of(&back).contains(&"Bash(git add:*)".to_owned()));
        // The user's own tick of the same command grants it again.
        let ticked = setup(
            PermissionMode::Ask,
            vec![
                removed("git add", AllowMatch::Prefix),
                entry("git add", AllowMatch::Prefix, true, AllowSource::SetHere),
            ],
            SetupSource::SetHere,
        );
        assert!(rules_of(&ticked).contains(&"Bash(git add:*)".to_owned()));
    }

    /// Ruling R24: a stored `baseline` entry, ticked or not, grants nothing in Safe auto.
    #[test]
    fn a_stored_baseline_entry_in_safe_auto_grants_nothing() {
        let auto = setup(
            PermissionMode::SafeAuto,
            vec![
                entry("git add", AllowMatch::Prefix, true, AllowSource::Baseline),
                removed("git commit", AllowMatch::Prefix),
            ],
            SetupSource::SetHere,
        );
        assert_eq!(rules_of(&auto), Vec::<String>::new());
    }

    /// Ruling R24: an entry set here equal to a baseline one folds into it: listed once, as
    /// baseline.
    #[test]
    fn a_set_here_entry_equal_to_a_baseline_one_folds_into_it() {
        let echo = entry("git status", AllowMatch::Prefix, true, AllowSource::SetHere);
        let ask = setup(PermissionMode::Ask, vec![echo], SetupSource::SetHere);
        let shown = shown(&ask);
        let status: Vec<&AllowEntry> = shown
            .iter()
            .filter(|entry| entry.text == "git status")
            .collect();
        assert_eq!(
            status,
            [&entry(
                "git status",
                AllowMatch::Prefix,
                true,
                AllowSource::Baseline
            )]
        );
        assert_eq!(rules_of(&ask), baseline_rules());
    }

    /// Ruling R-P1: a proposed entry equal to a baseline entry is listed once, as baseline.
    #[test]
    fn a_proposed_entry_equal_to_a_baseline_one_is_listed_once() {
        let proposed = entry("npm test", AllowMatch::Exact, false, AllowSource::Proposed);
        let ask = setup(PermissionMode::Ask, vec![proposed], SetupSource::Proposed);
        let shown = shown(&ask);
        let tests: Vec<&AllowEntry> = shown
            .iter()
            .filter(|entry| entry.text == "npm test")
            .collect();
        assert_eq!(tests.len(), 1, "{shown:?}");
        assert_eq!(tests[0].source, AllowSource::Baseline);
        assert!(rules_of(&ask).contains(&"Bash(npm test)".to_owned()));
        // The shown list again gives itself.
        let again = setup(PermissionMode::Ask, shown.clone(), SetupSource::Proposed);
        assert_eq!(super::shown(&again), shown);
    }

    /// F2: an exact entry is its command; a prefix ends in `:*`.
    #[test]
    fn an_exact_entry_is_its_command_and_a_prefix_ends_in_colon_star() {
        let list = set_here(vec![
            entry(
                "cat \"a b.txt\"",
                AllowMatch::Exact,
                true,
                AllowSource::SetHere,
            ),
            entry(
                "npm run build",
                AllowMatch::Prefix,
                true,
                AllowSource::SetHere,
            ),
        ]);
        let mut auto = setup(PermissionMode::SafeAuto, Vec::new(), SetupSource::Default);
        auto.allow_list = list;
        assert_eq!(
            rules_of(&auto),
            ["Bash(cat \"a b.txt\")", "Bash(npm run build:*)"]
        );
    }

    /// A proposed entry grants nothing until the user ticks it.
    #[test]
    fn a_proposed_entry_grants_nothing_until_granted() {
        let mut auto = setup(PermissionMode::SafeAuto, Vec::new(), SetupSource::Default);
        auto.allow_list = Shown {
            value: vec![entry(
                "npm run lint",
                AllowMatch::Exact,
                false,
                AllowSource::Proposed,
            )],
            source: SetupSource::Proposed,
        };
        assert_eq!(rules_of(&auto), Vec::<String>::new());
        auto.allow_list.value[0].granted = true;
        assert_eq!(rules_of(&auto), ["Bash(npm run lint)"]);
    }

    /// F1, Ruling R13: a `*` (a wildcard), a line break, no word or an end on a shell operator
    /// is refused; a list entry the rule refuses gives no rule.
    #[test]
    fn an_entry_with_a_star_or_newline_is_refused() {
        assert_eq!(
            valid_entry("rm -f build/*.tmp", AllowMatch::Prefix),
            Err(AllowError::Star)
        );
        assert_eq!(
            valid_entry("npm run\nlint", AllowMatch::Prefix),
            Err(AllowError::LineBreak)
        );
        assert_eq!(
            valid_entry("npm run\r", AllowMatch::Prefix),
            Ok(()),
            "a trailing break is trimmed"
        );
        assert_eq!(
            valid_entry("  ", AllowMatch::Prefix),
            Err(AllowError::Empty)
        );
        for (text, operator) in [
            ("npm run build &&", "&&"),
            ("npm test ||", "||"),
            ("npm test;", ";"),
            ("npm test | ", "|"),
        ] {
            assert_eq!(
                valid_entry(text, AllowMatch::Prefix),
                Err(AllowError::EndsOnOperator(operator)),
                "{text}"
            );
        }
        assert_eq!(valid_entry("npm run e2e:smoke", AllowMatch::Prefix), Ok(()));
        assert_eq!(valid_entry("cat \"a b.txt\"", AllowMatch::Prefix), Ok(()));
        let mut auto = setup(PermissionMode::SafeAuto, Vec::new(), SetupSource::Default);
        auto.allow_list = set_here(vec![entry(
            "rm -f build/*",
            AllowMatch::Exact,
            true,
            AllowSource::SetHere,
        )]);
        assert_eq!(rules_of(&auto), Vec::<String>::new());
    }

    /// Ruling R7: a prefix that holds a runner word grants every command the runner starts:
    /// refused, whatever its place, quotes, case or `.exe`. The engine cannot know which words a
    /// runner takes as a program, so it refuses when it cannot tell: a refusal costs one more
    /// card, never a grant.
    #[test]
    fn a_prefix_that_names_a_runner_is_refused() {
        for text in [
            "bash",
            "/bin/bash",
            "./bash",
            "bash -c",
            "env -u X",
            "env sh",
            "sudo bash",
            "time bash",
            "timeout 5 bash",
            "busybox sh",
            "\"/bin/bash\"",
            "'sh'",
            "BASH",
            "bash.exe",
            "FOO=1 bash",
            "npx vitest",
            "node x.js",
            "  bash ",
        ] {
            assert_eq!(
                valid_entry(text, AllowMatch::Prefix),
                Err(AllowError::Runner),
                "{text}"
            );
            let mut auto = setup(PermissionMode::SafeAuto, Vec::new(), SetupSource::Default);
            auto.allow_list = set_here(vec![entry(
                text,
                AllowMatch::Prefix,
                true,
                AllowSource::SetHere,
            )]);
            assert_eq!(rules_of(&auto), Vec::<String>::new(), "{text}");
        }
        for text in ["npm run", "cargo test", "git log", "nodemon", "bashful x"] {
            assert_eq!(valid_entry(text, AllowMatch::Prefix), Ok(()), "{text}");
        }
    }

    /// Ruling R7: an exact entry grants only that one command, so a runner in it is safe: real
    /// check commands (`npx tsc --noEmit`, `python3 -m pytest`, `node --test`) pass, and its
    /// other rules (no `*`, one line) still apply.
    #[test]
    fn an_exact_entry_may_hold_a_runner() {
        for text in [
            "npx tsc --noEmit",
            "python3 -m pytest",
            "node --test",
            "node -e \"console.log(3)\"",
            "bash",
            "env sh",
            "sudo -n ls",
        ] {
            assert_eq!(valid_entry(text, AllowMatch::Exact), Ok(()), "{text}");
        }
        assert_eq!(
            valid_entry("bash -c *", AllowMatch::Exact),
            Err(AllowError::Star)
        );
    }

    /// Ruling R7: a baseline of a Setup whose check holds a runner (`npx tsc --noEmit`) shows it
    /// and grants it: `shown` and `rules_of` agree.
    #[test]
    fn a_baseline_check_with_a_runner_is_shown_and_granted() {
        let mut ask = setup(PermissionMode::Ask, Vec::new(), SetupSource::Proposed);
        ask.checks.value = vec![
            Command::parse("npx tsc --noEmit").unwrap(),
            Command::parse("python3 -m pytest").unwrap(),
        ];
        let rules = rules_of(&ask);
        for text in ["npx tsc --noEmit", "python3 -m pytest"] {
            assert!(
                shown(&ask)
                    .iter()
                    .any(|entry| entry.text == text && entry.granted),
                "{text}"
            );
            assert!(rules.contains(&format!("Bash({text})")), "{rules:?}");
        }
    }
}
