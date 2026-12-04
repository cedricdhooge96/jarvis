//! The provider seam (spec §6): every one-shot agent call's argv, environment and stream read,
//! in one place. A rule says what it asks ([`AgentCall`]: the model, the effort, the schema,
//! the tools as data, the cost cap); [`CliAgent`] says how its CLI is asked and what its
//! stdout says ([`AgentOutput`]). No rule outside this module names a flag of a `claude -p`
//! call. `work/rate.rs`'s `run_print` is the one exec.
//!
//! A Worker's `--bg` argv (`worker::start_argv`, `relay::relay_argv`) stays where it is:
//! Workers are Claude-only. It takes its words and its `--settings` value
//! ([`CliAgent::session_settings`]) from here, with the [`SessionLock`] that keeps every
//! session (and, from Task 9, every check command) from writing to a code host, and the
//! repository's allow list rules (`allow_list::rules_of`) beside the lock's deny rules, and
//! the agent tool's hooks off unless the machine's setting turns them on ([`AgentHooks`],
//! issue #107); every `-p` call turns them off.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde_json::Value;

use super::ids::Timestamp;
use super::routing::{Effort, ModelClass, Tier};
use super::rules::WorkOutcome;
use super::token_use::Spent;
use super::workspace::UsageWindow;

/// The CLI an agent call runs: an enum with one variant, as `ai_reviewer::AiReviewer` (a
/// second provider is an issue of its own).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CliAgent {
    /// `claude -p`, its output the `stream-json` stream.
    Claude,
}

/// One agent call as a rule asks it: never the prompt, which goes on stdin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentCall {
    /// The model class; [`CliAgent::model_of`] writes it.
    pub class: ModelClass,
    /// The effort; none passes none.
    pub effort: Option<Effort>,
    /// The JSON schema the answer is asked in; none asks for text.
    pub schema: Option<String>,
    /// What the call may reach.
    pub tools: ToolPolicy,
    /// The cost cap; none sets none.
    pub budget: Option<UsdCap>,
}

/// A cost cap in whole US cents: no float in an argv.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UsdCap {
    /// The cap, in cents.
    pub cents: u32,
}

/// Whether the agent tool's own hooks run in a `--bg` session Jarvis starts or resumes (issue
/// #107, the machine setting "Agent tool hooks in Jarvis sessions"): a hook, a plugin's
/// above all, can make model calls of its own (a review of each commit or stop on a fixed top
/// model), outside the Item's ceiling and the usage rules. Off, the default, the session's
/// `--settings` carries `"disableAllHooks": true`, which turns off user, project, local and
/// plugin hooks (a managed policy's hooks keep running: only managed settings can stop them).
/// A one-shot `-p` call loads no settings file and runs with hooks off whatever this says
/// ([`CliAgent::argv`]).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum AgentHooks {
    /// No hook of the agent tool runs: no model call Jarvis cannot see or limit.
    #[default]
    Off,
    /// The user's settings decide, as in a session the user starts.
    On,
}

/// The settings key that turns off every hook below managed settings (Claude Code's settings
/// reference, `disableAllHooks`: user, project, local and plugin hooks, a custom status line
/// and file suggestion command; `--settings` sits above every file but managed).
const DISABLE_ALL_HOOKS: &str = "disableAllHooks";

/// The `--settings` value of every one-shot `-p` call: hooks off.
const PRINT_SETTINGS: &str = r#"{"disableAllHooks":true}"#;

/// The tools a call may use and how they are held, as data: the access rung. Its fields are
/// this module's, so the constructors here are the only rungs there are.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolPolicy {
    /// The only tools the call has; none is no tool at all.
    tools: Vec<String>,
    /// The rule over them.
    rule: ToolRule,
    /// Whether the host's `gh` login is kept in the call's environment.
    gh_login: bool,
}

/// The permission rule over a call's tools, under `dontAsk` (which refuses every call no rule
/// allows).
#[derive(Debug, Clone, PartialEq, Eq)]
enum ToolRule {
    /// No rule: the tools alone.
    None,
    /// These are refused, as a second layer.
    Disallow(Vec<String>),
    /// Only these are allowed.
    Allow(Vec<String>),
}

fn words(words: &[&str]) -> Vec<String> {
    words.iter().map(|word| (*word).to_owned()).collect()
}

impl ToolPolicy {
    /// The rater's and the QA author's: `Read`, `Grep` and `Glob`, no shell and no `git`
    /// (Ruling B-T2d): a "read-only" `git` allow-list is not read-only (`ls-remote
    /// --upload-pack=<cmd>` and `grep -O<cmd>` run commands, `--output=` writes files), so the
    /// engine decides what needed `git` itself. `Bash` refused as a second layer; no `gh`
    /// login.
    #[must_use]
    pub fn read_only() -> Self {
        Self {
            tools: words(&["Read", "Grep", "Glob"]),
            rule: ToolRule::Disallow(words(&["Bash"])),
            gh_login: false,
        }
    }

    /// The design check's (claim F2): `Read`, and `Bash` allowed only for the PR's two reads,
    /// with the `gh` login kept. No `gh api` rule: a contents rule does not match a real
    /// download under `dontAsk`, and a broad one reaches writes; the engine downloads the
    /// screenshots itself. `--allowedTools` alone does not restrict (claim F), so the tools
    /// are named too.
    #[must_use]
    pub fn design_check() -> Self {
        Self {
            tools: words(&["Read", "Bash"]),
            rule: ToolRule::Allow(words(&["Read", "Bash(gh pr view:*)", "Bash(gh pr diff:*)"])),
            gh_login: true,
        }
    }

    /// The rater's `github` rung (spec §3, fact 4): `Read`, `Grep`, `Glob` and `Bash`, `Bash`
    /// allowed only for the three `gh` reads of an issue and a PR, with the `gh` login kept.
    /// Under `dontAsk` a call no rule allows is refused, a chained command too ([C1]).
    #[must_use]
    pub fn github_reads() -> Self {
        Self {
            tools: words(&["Read", "Grep", "Glob", "Bash"]),
            rule: ToolRule::Allow(words(&[
                "Bash(gh issue view:*)",
                "Bash(gh pr view:*)",
                "Bash(gh pr diff:*)",
            ])),
            gh_login: true,
        }
    }

    /// The rater's `full` rung (spec §3, fact 5): also `WebFetch` and `WebSearch`, and `Bash`,
    /// `WebFetch` and `WebSearch` allowed by name (under `dontAsk` a tool no rule allows is
    /// refused), with the `gh` login kept.
    #[must_use]
    pub fn full() -> Self {
        Self {
            tools: words(&["Read", "Grep", "Glob", "Bash", "WebFetch", "WebSearch"]),
            rule: ToolRule::Allow(words(&["Bash", "WebFetch", "WebSearch"])),
            gh_login: true,
        }
    }

    /// The automated QA run's (issue #67): `Read`, `Write` and `Bash`, `Bash` allowed only for
    /// `npx` and `node` (the browser and its script), `Read` and `Edit` (which holds `Write`)
    /// only inside the run's own work folder `folder` (an absolute path on the call's host, outside
    /// the worktree the call runs in); no `gh` login. Under `dontAsk` a call no rule allows is
    /// refused, a chained command too ([C1]).
    #[must_use]
    pub fn automated_qa(folder: &str) -> Self {
        let inside = format!("{}/**", absolute_rule_path(folder));
        Self {
            tools: words(&["Read", "Write", "Bash"]),
            rule: ToolRule::Allow(vec![
                "Bash(npx:*)".to_owned(),
                "Bash(node:*)".to_owned(),
                format!("Read({inside})"),
                format!("Edit({inside})"),
            ]),
            gh_login: false,
        }
    }

    /// The commands this policy's `Bash` may run, in its rule's order: each `Bash(<command>:*)`
    /// it allows (issue #139: the QA author is told the automated run's from this, so the two
    /// cannot drift). None when the rule allows no `Bash` command by name.
    #[must_use]
    pub fn bash_commands(&self) -> Vec<&str> {
        match &self.rule {
            ToolRule::Allow(rules) => rules
                .iter()
                .filter_map(|rule| rule.strip_prefix("Bash(")?.strip_suffix(":*)"))
                .collect(),
            ToolRule::None | ToolRule::Disallow(_) => Vec::new(),
        }
    }

    /// No tool at all (`--tools ""`), no `gh` login: the test set's judge ([C3]).
    #[must_use]
    pub fn no_tools() -> Self {
        Self {
            tools: Vec::new(),
            rule: ToolRule::None,
            gh_login: false,
        }
    }
}

/// `folder` as a permission rule names an absolute path: `//` and the path from the root
/// (`/home/me/x` reads `//home/me/x`); a Windows path's backslashes as slashes after `//`.
fn absolute_rule_path(folder: &str) -> String {
    let folder = folder.trim_end_matches(['/', '\\']).replace('\\', "/");
    format!("//{}", folder.trim_start_matches('/'))
}

/// The tools of the call's host, as its helper probed them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostTools {
    /// The `claude` the call runs.
    pub claude: PathBuf,
    /// The host's `git`, when it has one.
    pub git: Option<PathBuf>,
    /// The host's `gh`, when it has one.
    pub gh: Option<PathBuf>,
    /// The helper's `PATH` entries.
    pub path: Vec<PathBuf>,
    /// The host user's home folder.
    pub home: PathBuf,
}

/// A call's environment: what it sets and what it unsets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentEnv {
    /// The variables set.
    pub env: BTreeMap<String, String>,
    /// The variables unset.
    pub env_remove: Vec<String>,
}

/// The `gh` config folder of a call without the `gh` login, under the host's home: nothing
/// creates it, so `gh` finds no login there.
const NO_GH_CONFIG: &str = ".local/share/jarvis-app/no-gh-config";

/// The variable that wins over `--effort` (fact 8): unset in every call, so the call's own
/// effort holds.
const EFFORT_LEVEL: &str = "CLAUDE_CODE_EFFORT_LEVEL";

/// The variable that turns the advisor off (fact 8, U13): set to `1` in every call the app
/// starts.
const DISABLE_ADVISOR: &str = "CLAUDE_CODE_DISABLE_ADVISOR_TOOL";

/// The variables that would hand `gh` a token.
const GH_TOKENS: [&str; 4] = [
    "GH_TOKEN",
    "GITHUB_TOKEN",
    "GH_ENTERPRISE_TOKEN",
    "GITHUB_ENTERPRISE_TOKEN",
];

/// The git setting that sends every push to a GitHub URL to a remote helper that does not
/// exist (F2): `url.<base>.pushInsteadOf` takes a URL that starts with a value, so the push
/// fails with "remote helper 'jarvis-no-push' aborted session" in every form (plain, `-C`,
/// `sh -c`, an explicit URL); a fetch is not rewritten.
const NO_PUSH_KEY: &str = "url.jarvis-no-push://blocked/.pushInsteadOf";

/// The URL starts [`NO_PUSH_KEY`] rewrites: every form a GitHub remote is written in (the scp
/// form, https, `ssh://`, `git://`, http; Ruling R24).
const NO_PUSH_URLS: [&str; 5] = [
    "git@github.com:",
    "https://github.com/",
    "ssh://git@github.com/",
    "git://github.com/",
    "http://github.com/",
];

/// The deny rules of a session (F1: prefix rules only, a layer, not the boundary).
///
/// The last four stop `git log`, `git diff`, `git show` and `git stash` (`stash show -p`) writing
/// a file with `--output=<path>`, also outside the worktree (P3 Task 10, D15, D15-b, F3). A deny
/// rule wins over the Ask baseline's `git log:*`, `git diff:*`, `git show:*` and `git stash:*`
/// prefixes; a plain `git log` still runs.
const SESSION_DENY: [&str; 9] = [
    "Bash(git push:*)",
    "Bash(gh pr:*)",
    "Bash(gh issue:*)",
    "Bash(gh api:*)",
    "Bash(gh repo:*)",
    "Bash(git log *--output*)",
    "Bash(git diff *--output*)",
    "Bash(git show *--output*)",
    "Bash(git stash *--output*)",
];

/// What locks an agent's session out of every code host write (P1 Task 8, F1, F2, D3): the
/// git setting that blocks every push to GitHub, `gh` signed out (an unmade config folder on
/// the host and no token) and, for a `--bg` session, the deny rules. One value for every
/// place an agent's code runs: a session's `--settings` ([`CliAgent::session_settings`]) and
/// a check command's `env` and `envRemove` (Ruling R23, Task 9). An agent can still undo an
/// environment variable (`env -u`): defence in depth, and the prompt says no write too.
///
/// The lock wins over the environment: a `GIT_CONFIG_COUNT` the user set is replaced, never
/// merged (the run side logs it).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionLock {
    /// `GH_CONFIG_DIR`: the rater's unmade folder under the host's home.
    gh_config: String,
}

impl SessionLock {
    /// The lock of a session on a host whose user's home is `home`: `gh`'s config is
    /// `<home>/.local/share/jarvis-app/no-gh-config`, the folder the rater's calls already
    /// take. Nothing creates it, so `gh` finds no login there; nothing has to make it on a
    /// remote host either.
    #[must_use]
    pub fn on_host(home: &Path) -> Self {
        Self {
            gh_config: format!(
                "{}/{NO_GH_CONFIG}",
                home.to_string_lossy().trim_end_matches('/')
            ),
        }
    }

    /// The variables the lock sets: `GIT_CONFIG_COUNT=5` with the five keys and values of the
    /// push block, `GH_CONFIG_DIR`, and `GH_TOKEN` and `GITHUB_TOKEN` empty (an empty token is
    /// no token to `gh`).
    #[must_use]
    pub fn env(&self) -> BTreeMap<String, String> {
        let mut env = BTreeMap::from([(
            "GIT_CONFIG_COUNT".to_owned(),
            NO_PUSH_URLS.len().to_string(),
        )]);
        for (index, url) in NO_PUSH_URLS.iter().enumerate() {
            env.insert(format!("GIT_CONFIG_KEY_{index}"), NO_PUSH_KEY.to_owned());
            env.insert(format!("GIT_CONFIG_VALUE_{index}"), (*url).to_owned());
        }
        env.insert("GH_CONFIG_DIR".to_owned(), self.gh_config.clone());
        env
    }

    /// The variables a command unsets: every variable that would hand `gh` a token. A
    /// session's `--settings` can only set, so it writes each of them empty.
    #[must_use]
    pub fn env_remove(&self) -> Vec<String> {
        GH_TOKENS.map(str::to_owned).to_vec()
    }
}

/// The account's usage windows, as the last `rate_limit_event` of a stream named them
/// (claim 10).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsageWindows {
    /// The five-hour window; none when the event did not name it.
    pub five_hour: Option<UsageWindow>,
    /// The seven-day window; none when the event did not name it.
    pub seven_day: Option<UsageWindow>,
}

/// What a call's stdout says, whichever way the call ended.
#[derive(Debug, Clone, PartialEq)]
pub struct AgentOutput {
    /// The windows of the stream's last `rate_limit_event` that names one: kept when the
    /// call failed, as the one that ends a call at its limit is the reading that matters most.
    pub windows: Option<UsageWindows>,
    /// The model's id as the stream's `system`/`init` line named it (`claude-haiku-5-5`).
    pub model_id: Option<String>,
    /// The result object, or why the stream has none.
    pub result: Result<AgentResult, String>,
}

/// The result object of a call: the `result` line of the stream. What it says (`is_error`, no
/// `structured`) is the caller's.
#[derive(Debug, Clone, PartialEq)]
pub struct AgentResult {
    /// The object the schema asked for.
    pub structured: Option<Value>,
    /// The final text, or the error.
    pub text: Option<String>,
    /// What the call cost; for the log.
    pub cost_usd: Option<f64>,
    /// The token counts; for the log.
    pub usage: Option<Value>,
    /// Whether the call failed.
    pub is_error: bool,
    /// The result's kind (`success`, `error_max_budget_usd`).
    pub subtype: Option<String>,
    /// The tool calls the permission mode denied; for the log.
    pub permission_denials: Vec<Value>,
    /// How long the call took, as the CLI counted it.
    pub duration_ms: Option<u64>,
}

/// The `subtype` of a call the cost cap ended (fact 2).
const COST_CAP_SUBTYPE: &str = "error_max_budget_usd";

impl AgentResult {
    /// Whether `--max-budget-usd` ended the call (fact 2: exit 1, `is_error`, no
    /// `structured_output`; its cost can pass the cap).
    #[must_use]
    pub fn stopped_at_cost_cap(&self) -> bool {
        self.subtype.as_deref() == Some(COST_CAP_SUBTYPE)
    }

    /// The call's tokens: every `*_tokens` count of its `usage`, summed; 0 without one.
    #[must_use]
    pub fn tokens(&self) -> u64 {
        self.usage
            .as_ref()
            .map_or(0, super::transcript::usage_tokens)
    }
}

/// The `result` line's fields as the engine reads them: a line with no `is_error` bool, or a
/// field of another type than these, is no result object. The fields the engine only passes
/// on (`subtype`, `duration_ms`) are read as any value, so they never refuse a line.
#[derive(Deserialize)]
struct ResultLine {
    is_error: bool,
    result: Option<String>,
    structured_output: Option<Value>,
    total_cost_usd: Option<f64>,
    usage: Option<Value>,
    #[serde(default)]
    permission_denials: Vec<Value>,
    subtype: Option<Value>,
    duration_ms: Option<Value>,
}

impl From<ResultLine> for AgentResult {
    fn from(line: ResultLine) -> Self {
        Self {
            structured: line.structured_output,
            text: line.result,
            cost_usd: line.total_cost_usd,
            usage: line.usage,
            is_error: line.is_error,
            subtype: line
                .subtype
                .and_then(|word| word.as_str().map(str::to_owned)),
            permission_denials: line.permission_denials,
            duration_ms: line.duration_ms.as_ref().and_then(Value::as_u64),
        }
    }
}

/// Why a stream has no result object to read.
const NO_RESULT_LINE: &str = "the stream ends with no result line";

impl CliAgent {
    /// The cell of a Tier word stored before the routing (spec §8.3): `sonnet/medium` is
    /// `c2/medium`, `sonnet/high` `c2/high`, `opus/medium` `c3/medium`; none for any other word.
    /// Those words were Claude's, so they are read here, the one place that names a model.
    #[must_use]
    pub(crate) fn legacy_tier(word: &str) -> Option<Tier> {
        let (class, effort) = match word {
            "sonnet/medium" => (ModelClass::C2, Effort::Medium),
            "sonnet/high" => (ModelClass::C2, Effort::High),
            "opus/medium" => (ModelClass::C3, Effort::Medium),
            _ => return None,
        };
        Some(Tier::new(class, effort))
    }

    /// The provider's model word for `class`, for `--model` (Claude: `haiku`, `sonnet`,
    /// `opus`, `fable`).
    #[must_use]
    pub fn model_of(self, class: ModelClass) -> &'static str {
        match self {
            Self::Claude => match class {
                ModelClass::C1 => "haiku",
                ModelClass::C2 => "sonnet",
                ModelClass::C3 => "opus",
                ModelClass::C4 => "fable",
            },
        }
    }

    /// The provider's effort word for `effort` on `class`'s model, for `--effort`. The class
    /// is asked as a provider's efforts may vary by model; Claude takes all five words on every
    /// class (a level a model lacks falls back to the highest one below it, by the CLI's own
    /// rule).
    #[must_use]
    pub fn effort_of(self, class: ModelClass, effort: Effort) -> &'static str {
        match (self, class) {
            (Self::Claude, _) => effort.word(),
        }
    }

    /// The name the HUD shows for `class` (Claude: its model word).
    #[must_use]
    pub fn label(self, class: ModelClass) -> &'static str {
        match self {
            Self::Claude => self.model_of(class),
        }
    }

    /// A Tier in the words a text shows it (a history line, the gate's plan, a card):
    /// `<label>/<effort>`, Claude's `opus/medium`, never the wire's cell (spec §8.1).
    #[must_use]
    pub fn tier_text(self, tier: Tier) -> String {
        format!(
            "{}/{}",
            self.label(tier.class),
            self.effort_of(tier.class, tier.effort)
        )
    }

    /// The call's argv: fixed text, the call's words and its schema, never the prompt. One
    /// order for every call:
    ///
    /// `claude -p --model M [--effort E] --output-format stream-json --verbose [--json-schema
    /// S] [--max-budget-usd B] --no-session-persistence --strict-mcp-config --setting-sources
    /// "" --settings {"disableAllHooks":true} --permission-mode dontAsk --tools T
    /// (--disallowedTools … | --allowedTools …)`
    ///
    /// It ends with a list flag's value, so no free text could follow it. The output is
    /// `stream-json` (which needs `--verbose`): its `rate_limit_event` carries the account's
    /// windows and its `result` line is the result object (claim 10). `--setting-sources ""`
    /// loads no settings file (Ruling B-T2f): not the user's (its MCP servers and plugins),
    /// and not the clone's `.claude/settings*.json`, whose hooks or `apiKeyHelper` would run
    /// commands as the user, or whose shipped allow rules would widen the call. `--settings`
    /// (the command line's layer, which no `--setting-sources` value names) turns every hook
    /// off besides (issue #107): a plugin that reaches the call another way runs no model
    /// call of its own in it, whatever [`AgentHooks`] the machine sets for sessions.
    #[must_use]
    pub fn argv(self, call: &AgentCall) -> Vec<String> {
        match self {
            Self::Claude => {
                let mut argv = words(&["claude", "-p", "--model"]);
                argv.push(self.model_of(call.class).to_owned());
                if let Some(effort) = call.effort {
                    let word = self.effort_of(call.class, effort);
                    argv.extend(["--effort".to_owned(), word.to_owned()]);
                }
                argv.extend(words(&["--output-format", "stream-json", "--verbose"]));
                if let Some(schema) = &call.schema {
                    argv.extend(["--json-schema".to_owned(), schema.clone()]);
                }
                if let Some(UsdCap { cents }) = call.budget {
                    let cap = format!("{}.{:02}", cents / 100, cents % 100);
                    argv.extend(["--max-budget-usd".to_owned(), cap]);
                }
                argv.extend(words(&[
                    "--no-session-persistence",
                    "--strict-mcp-config",
                    "--setting-sources",
                    "",
                    "--settings",
                    PRINT_SETTINGS,
                    "--permission-mode",
                    "dontAsk",
                    "--tools",
                ]));
                argv.push(call.tools.tools.join(","));
                let (flag, list) = match &call.tools.rule {
                    ToolRule::None => return argv,
                    ToolRule::Disallow(list) => ("--disallowedTools", list),
                    ToolRule::Allow(list) => ("--allowedTools", list),
                };
                argv.push(flag.to_owned());
                argv.extend(list.iter().cloned());
                argv
            }
        }
    }

    /// The call's environment on a host with `tools`: `claude`'s and `git`'s folders first on
    /// the `PATH`, since an app started from a desktop has a bare one (`claude` itself reads
    /// the clone's state with `git`); empty and relative entries dropped, as they would
    /// resolve against the clone the call runs in. Without the `gh` login (`policy.gh_login`
    /// false): an unmade `GH_CONFIG_DIR`, the token variables unset and `gh`'s own folder off
    /// the `PATH`. With it, `gh`'s folder third and no token unset. Every call, whatever its
    /// rung, unsets `CLAUDE_CODE_EFFORT_LEVEL` (it wins over `--effort`) and sets
    /// `CLAUDE_CODE_DISABLE_ADVISOR_TOOL=1` (U13: no advisor in any call the app starts).
    ///
    /// The host is POSIX (a Windows local host is phase 4): the `PATH` is joined with `:` and
    /// a path that is not UTF-8 is written lossily.
    #[must_use]
    pub fn env(self, policy: &ToolPolicy, tools: &HostTools) -> AgentEnv {
        match self {
            Self::Claude => {
                let folder = |tool: &Path| {
                    tool.parent()
                        .filter(|folder| !folder.as_os_str().is_empty())
                        .map(Path::to_path_buf)
                };
                let gh_folder = tools.gh.as_deref().and_then(folder);
                let first: Vec<PathBuf> = folder(&tools.claude)
                    .into_iter()
                    .chain(tools.git.as_deref().and_then(folder))
                    .chain(gh_folder.clone().filter(|_| policy.gh_login))
                    .collect();
                // Without the login gh's folder stays only as claude's or git's, which `first`
                // already holds.
                let rest = tools
                    .path
                    .iter()
                    .filter(|entry| policy.gh_login || Some(*entry) != gh_folder.as_ref())
                    .cloned();
                let mut path: Vec<PathBuf> = Vec::new();
                for entry in first
                    .into_iter()
                    .chain(rest)
                    .filter(|entry| entry.has_root())
                {
                    if !path.contains(&entry) {
                        path.push(entry);
                    }
                }
                let path: Vec<String> = path
                    .iter()
                    .map(|entry| entry.to_string_lossy().into_owned())
                    .collect();
                let mut env = BTreeMap::from([
                    ("PATH".to_owned(), path.join(":")),
                    (DISABLE_ADVISOR.to_owned(), "1".to_owned()),
                ]);
                let mut env_remove = vec![EFFORT_LEVEL.to_owned()];
                if !policy.gh_login {
                    let gh_config = format!(
                        "{}/{NO_GH_CONFIG}",
                        tools.home.to_string_lossy().trim_end_matches('/')
                    );
                    env.insert("GH_CONFIG_DIR".to_owned(), gh_config);
                    env_remove.extend(GH_TOKENS.map(str::to_owned));
                }
                AgentEnv { env, env_remove }
            }
        }
    }

    /// The `--settings` value of a `--bg` session the app starts or resumes (U13, spec §8.8;
    /// P1 Task 8; P2 Task 5): `{"env":{…},"permissions":{"allow":[…],"deny":[…]}}`. The env holds
    /// `CLAUDE_CODE_DISABLE_ADVISOR_TOOL=1`, `CLAUDE_CODE_EFFORT_LEVEL=<effort>` (the same word
    /// as its `--effort`; with no Tier, an adopted Worker's copy, none), the `lock`'s variables
    /// and each variable it unsets, empty; `deny` the lock's rules. A `--bg` session takes the
    /// shared daemon's environment, never the caller's (claude 2.1.323), so the call's own
    /// environment cannot reach it: a variable in `--settings`' `env` does, and wins over
    /// `--effort` and the daemon's own variable. A resume copy keeps none of the first start's
    /// env (F9), so every argv that starts or resumes a session passes this again. `allow` is
    /// `rules`, the repository's allow list (`allow_list::rules_of`: the user's own entries,
    /// each checked by `allow_list::valid_entry`); `deny` the lock's rules, which win over any
    /// of them (F2), then the role's `deny` (a Brainstorm session's `Edit`, `Write`,
    /// `NotebookEdit`, D7). With `hooks` [`AgentHooks::Off`] the top level holds
    /// `"disableAllHooks": true` (issue #107); on, no hooks key. One argv element, its text
    /// JSON: never a shell string.
    #[must_use]
    pub fn session_settings(
        self,
        tier: Option<Tier>,
        lock: &SessionLock,
        rules: &[String],
        deny: &[String],
        hooks: AgentHooks,
    ) -> String {
        match self {
            Self::Claude => {
                let mut env = serde_json::Map::new();
                env.insert(DISABLE_ADVISOR.to_owned(), Value::from("1"));
                if let Some(tier) = tier {
                    let word = self.effort_of(tier.class, tier.effort);
                    env.insert(EFFORT_LEVEL.to_owned(), Value::from(word));
                }
                for (key, value) in lock.env() {
                    env.insert(key, Value::from(value));
                }
                for key in lock.env_remove() {
                    env.insert(key, Value::from(""));
                }
                let deny: Vec<&str> = SESSION_DENY
                    .iter()
                    .copied()
                    .chain(deny.iter().map(String::as_str))
                    .collect();
                let mut settings = serde_json::json!({
                    "env": env,
                    "permissions": { "allow": rules, "deny": deny },
                });
                if hooks == AgentHooks::Off
                    && let Some(top) = settings.as_object_mut()
                {
                    top.insert(DISABLE_ALL_HOOKS.to_owned(), Value::Bool(true));
                }
                settings.to_string()
            }
        }
    }

    /// Reads a call's stdout: the result object of its last `{"type":"result",…}` line, else
    /// why there is none (a last line that is no JSON, or no such line); and, whatever came,
    /// the windows of its last `rate_limit_event` line that names one, and the model id of its
    /// `system`/`init` line. A stream cut short (a timeout, a crash, the stdout cap) keeps
    /// the windows that arrived.
    ///
    /// The result line need not be the last: claude 2.1.319 under
    /// `CLAUDE_CODE_ENTRYPOINT=claude-desktop` (an app started from a desktop session inherits
    /// it) writes its `task_summary` idle clear after the result, at exit 0.
    #[must_use]
    pub fn read_output(self, stdout: &str) -> AgentOutput {
        match self {
            Self::Claude => {
                let lines: Vec<&str> = stdout
                    .lines()
                    .filter(|line| !line.trim().is_empty())
                    .collect();
                AgentOutput {
                    windows: lines.iter().rev().find_map(|line| windows_of(line)),
                    model_id: lines.iter().find_map(|line| model_of(line)),
                    result: result_of(&lines),
                }
            }
        }
    }
}

/// The result object of a stream's lines, or why it is none.
fn result_of(lines: &[&str]) -> Result<AgentResult, String> {
    let not_json = |error: serde_json::Error| format!("the result is not JSON: {error}");
    let found = lines
        .iter()
        .rev()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .find(|line| line.get("type").and_then(Value::as_str) == Some("result"));
    if let Some(result) = found {
        return serde_json::from_value::<ResultLine>(result)
            .map(AgentResult::from)
            .map_err(not_json);
    }
    // A last line that does not parse may be the result line, cut short.
    let last = lines.last().ok_or(NO_RESULT_LINE)?;
    serde_json::from_str::<Value>(last).map_err(not_json)?;
    Err(NO_RESULT_LINE.to_owned())
}

/// The `model` of one stream line, when it is the `{"type":"system","subtype":"init"}` line
/// (claude 2.1.318 names the model's id there, and no effort).
fn model_of(line: &str) -> Option<String> {
    let line: Value = serde_json::from_str(line).ok()?;
    let field = |key: &str| line.get(key).and_then(Value::as_str);
    if field("type") != Some("system") || field("subtype") != Some("init") {
        return None;
    }
    field("model")
        .filter(|model| !model.is_empty())
        .map(str::to_owned)
}

/// One window of a `rate_limit_event`: `rate_limit_info.unifiedWindows.<window>`. Its
/// `status` is not read.
#[derive(Debug, Deserialize)]
struct EventWindow {
    /// The part of the window used, a fraction.
    utilization: f64,
    /// When the window resets, in epoch seconds: a float is read too (and truncated), so a
    /// fractional instant never drops the whole event.
    #[serde(rename = "resetsAt")]
    resets_at: f64,
}

/// `rate_limit_info.unifiedWindows` (snake case window names under a camel case key). A window
/// key it does not name (`seven_day_overage_included`, which a call on the top class adds,
/// [C8]) is ignored, never a parse failure: the rules read the week and the five hours only. A
/// window that does not read is none, never a lost event (whole-branch review M13: the window
/// rule must not fail open on one odd field).
#[derive(Debug, Deserialize)]
struct UnifiedWindows {
    #[serde(default, deserialize_with = "lenient")]
    five_hour: Option<EventWindow>,
    #[serde(default, deserialize_with = "lenient")]
    seven_day: Option<EventWindow>,
}

/// A field read as `T` when it reads, else none: one odd field drops itself, not its event.
fn lenient<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::de::DeserializeOwned,
{
    let value = Value::deserialize(deserializer)?;
    Ok(serde_json::from_value(value).ok())
}

/// `rate_limit_info` of a `rate_limit_event` line.
#[derive(Debug, Deserialize)]
struct RateLimitInfo {
    /// `allowed`, or `rejected` when the call ended at the limit of `rateLimitType`.
    #[serde(default, deserialize_with = "lenient")]
    status: Option<String>,
    /// The window the event is about (`seven_day`, `five_hour`).
    #[serde(rename = "rateLimitType", default, deserialize_with = "lenient")]
    rate_limit_type: Option<String>,
    /// When that window resets, in epoch seconds.
    #[serde(rename = "resetsAt", default, deserialize_with = "lenient")]
    resets_at: Option<f64>,
    #[serde(rename = "unifiedWindows", default, deserialize_with = "lenient")]
    unified_windows: Option<UnifiedWindows>,
}

/// What `status` says when a call ended at its limit.
const LIMIT_REJECTED: &str = "rejected";

/// A used fraction's whole percent, floored (spec §8.7: a rounding never asks a card early, so
/// 0.596 is 59). The float's own error is guarded: `0.58 * 100` is `57.99…`, and reads 58.
fn floored_percent(fraction: f64) -> f64 {
    (fraction * 100.0 + 1e-6).floor()
}

impl EventWindow {
    /// The window as `workspace.usage` writes it: a whole percent, floored, and an ISO instant; none
    /// for a fraction that is no number from 0 to 1, or a reset that is no finite number.
    fn usage(&self) -> Option<UsageWindow> {
        // An overspent window (a fraction past 1, review I1) is used up, never no reading.
        let percent = floored_percent(self.utilization).clamp(0.0, 100.0);
        usage_of(percent, self.resets_at)
    }
}

/// A window of `percent` (whole, from 0 to 100) resetting at `resets_s` epoch seconds.
fn usage_of(percent: f64, resets_s: f64) -> Option<UsageWindow> {
    if !(0.0..=100.0).contains(&percent) || !resets_s.is_finite() {
        return None;
    }
    #[expect(
        clippy::cast_possible_truncation,
        reason = "whole seconds wanted; `as` saturates a finite float out of range"
    )]
    let resets_s = resets_s.trunc() as i64;
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a whole number from 0 to 100, checked above"
    )]
    let percent = percent as u64;
    Some(UsageWindow {
        used_percentage: percent.into(),
        resets_at: Timestamp::from_epoch_millis(resets_s.saturating_mul(1000)),
    })
}

/// The windows of one stream line, when it is a `rate_limit_event` that names one. A call that
/// ended at its limit (`status` `rejected`, spec §8.7: the probe's "reading of 100 %") reads
/// the window its `rateLimitType` names (the week when it names neither) as used up, at the
/// reset the event gives for it.
fn windows_of(line: &str) -> Option<UsageWindows> {
    let line: Value = serde_json::from_str(line).ok()?;
    if line.get("type").and_then(Value::as_str) != Some("rate_limit_event") {
        return None;
    }
    let info: RateLimitInfo = serde_json::from_value(line.get("rate_limit_info")?.clone()).ok()?;
    let unified = info.unified_windows.as_ref();
    let mut windows = UsageWindows {
        five_hour: unified
            .and_then(|unified| unified.five_hour.as_ref())
            .and_then(EventWindow::usage),
        seven_day: unified
            .and_then(|unified| unified.seven_day.as_ref())
            .and_then(EventWindow::usage),
    };
    if info.status.as_deref() == Some(LIMIT_REJECTED) {
        // The window the type names; a type that names neither fails closed: the week reads
        // 100 % whatever week the event also named (a call at a limit is a reading of 100 %,
        // spec §8.7; the card is asked, and the user can say Yes).
        let week = unified.and_then(|unified| unified.seven_day.as_ref());
        let (named, window) = match info.rate_limit_type.as_deref() {
            Some("five_hour") => (
                unified.and_then(|unified| unified.five_hour.as_ref()),
                &mut windows.five_hour,
            ),
            Some("seven_day") | None => (week, &mut windows.seven_day),
            Some(_) => (None, &mut windows.seven_day),
        };
        let named = named.or(week);
        let resets = named.map(|named| named.resets_at).or(info.resets_at);
        if let Some(used_up) = resets.and_then(|resets| usage_of(100.0, resets)) {
            *window = Some(used_up);
        }
    }
    (windows.five_hour.is_some() || windows.seven_day.is_some()).then_some(windows)
}

/// What `workspace.usage` becomes after `call`, whose stream said `output`: its model the call's
/// model word ([`CliAgent::model_of`]), its model id the stream's `init` line's (else that
/// word), its effort the call's effort word, and the windows (the commit stamps an Agent's
/// `at`); and the call's `spent` tokens (issue #96), counted whether the stream named a window
/// or not. None when the stream carried no windows and the call has no tokens to count: the
/// model id alone is no reading of the account.
#[must_use]
pub(crate) fn seen_with(
    call: &AgentCall,
    output: &AgentOutput,
    spent: Option<Spent>,
) -> Option<WorkOutcome> {
    if output.windows.is_none() && spent.is_none() {
        return None;
    }
    let windows = output.windows.clone();
    let agent = CliAgent::Claude;
    let model = agent.model_of(call.class).to_owned();
    Some(WorkOutcome::Agent {
        model_id: output.model_id.clone().unwrap_or_else(|| model.clone()),
        model,
        effort: call
            .effort
            .map(|effort| agent.effort_of(call.class, effort).to_owned()),
        five_hour: windows
            .as_ref()
            .and_then(|windows| windows.five_hour.clone()),
        seven_day: windows.and_then(|windows| windows.seven_day),
        spent,
    })
}

/// The `workspace.usage` outcome of two calls of one try loop: `later`'s windows when it read
/// any, else `earlier`'s; the tokens of both calls when they are of one Item and step
/// ([`Spent::and`]), else the later's alone. A call that failed is paid all the same.
#[must_use]
pub(crate) fn seen_after(
    later: Option<WorkOutcome>,
    earlier: Option<WorkOutcome>,
) -> Option<WorkOutcome> {
    let (
        Some(WorkOutcome::Agent {
            spent: later_spent,
            five_hour,
            seven_day,
            model,
            model_id,
            effort,
        }),
        Some(WorkOutcome::Agent {
            spent: earlier_spent,
            five_hour: earlier_five,
            seven_day: earlier_seven,
            model: earlier_model,
            model_id: earlier_id,
            effort: earlier_effort,
        }),
    ) = (&later, &earlier)
    else {
        return later.or(earlier);
    };
    let spent = match (later_spent, earlier_spent) {
        (Some(later), earlier) => Some(later.clone().and(earlier.as_ref())),
        (None, earlier) => earlier.clone(),
    };
    if five_hour.is_some() || seven_day.is_some() {
        return Some(WorkOutcome::Agent {
            model: model.clone(),
            model_id: model_id.clone(),
            effort: effort.clone(),
            five_hour: five_hour.clone(),
            seven_day: seven_day.clone(),
            spent,
        });
    }
    Some(WorkOutcome::Agent {
        model: earlier_model.clone(),
        model_id: earlier_id.clone(),
        effort: earlier_effort.clone(),
        five_hour: earlier_five.clone(),
        seven_day: earlier_seven.clone(),
        spent,
    })
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::path::PathBuf;

    use serde_json::json;

    use super::{
        AgentCall, AgentEnv, AgentHooks, AgentOutput, CliAgent, HostTools, SessionLock, ToolPolicy,
        ToolRule, UsageWindows, UsdCap, seen_with,
    };
    use crate::domain::design_check;
    use crate::domain::flow::RaterSettings;
    use crate::domain::qa::qa_call;
    use crate::domain::rating::{rater_call, rating_schema};
    use crate::domain::routing::{Effort, ModelClass, Tier};
    use crate::domain::{Timestamp, UsageWindow, WorkOutcome};

    const AGENT: CliAgent = CliAgent::Claude;

    /// The seam's mapping takes the class beside the effort (spec §8.1: a provider whose
    /// efforts vary by model needs it); Claude takes every effort word on every class.
    #[test]
    fn effort_of_takes_the_class() {
        for class in ModelClass::ALL {
            let words: Vec<&str> = Effort::ALL
                .into_iter()
                .map(|effort| AGENT.effort_of(class, effort))
                .collect();
            assert_eq!(words, ["low", "medium", "high", "xhigh", "max"], "{class}");
        }
    }

    #[test]
    fn each_class_has_its_model_word_and_label() {
        let models: Vec<&str> = ModelClass::ALL
            .into_iter()
            .map(|class| AGENT.model_of(class))
            .collect();
        assert_eq!(models, ["haiku", "sonnet", "opus", "fable"]);
        for class in ModelClass::ALL {
            assert_eq!(AGENT.label(class), AGENT.model_of(class));
        }
    }

    /// A text names a Tier in the provider's words, so today's lines keep theirs.
    #[test]
    fn a_tier_reads_in_the_providers_words() {
        let text = |class, effort| AGENT.tier_text(Tier::new(class, effort));
        assert_eq!(text(ModelClass::C2, Effort::High), "sonnet/high");
        assert_eq!(text(ModelClass::C3, Effort::Medium), "opus/medium");
        assert_eq!(text(ModelClass::C4, Effort::Max), "fable/max");
    }

    /// The three Tier words stored before the routing read back as their cells, and a text
    /// shows each cell in the same words.
    #[test]
    fn the_stored_tier_words_read_as_their_cells() {
        let words = ["sonnet/medium", "sonnet/high", "opus/medium"];
        let cells: Vec<String> = words
            .into_iter()
            .map(|word| CliAgent::legacy_tier(word).unwrap().to_string())
            .collect();
        assert_eq!(cells, ["c2/medium", "c2/high", "c3/medium"]);
        for word in words {
            assert_eq!(AGENT.tier_text(CliAgent::legacy_tier(word).unwrap()), word);
        }
    }

    /// The rater's call on the default settings, unguarded.
    fn default_rater_call(schema: &str) -> AgentCall {
        rater_call(&RaterSettings::default(), false, schema.to_owned())
    }

    fn rater_argv(schema: &str) -> Vec<String> {
        AGENT.argv(&default_rater_call(schema))
    }

    fn qa_argv(schema: &str) -> Vec<String> {
        AGENT.argv(&AgentCall {
            schema: Some(schema.to_owned()),
            ..qa_call(&crate::domain::repo_settings::RepoSettings::defaults().bounds())
        })
    }

    fn rating_env(tools: &HostTools) -> AgentEnv {
        AGENT.env(&ToolPolicy::read_only(), tools)
    }

    fn owned(args: &[&str]) -> Vec<String> {
        args.iter().map(|arg| (*arg).to_owned()).collect()
    }

    /// The read-only rung's argv on `model` at `effort` with a one-dollar cap: the stream, the
    /// schema, the cap, no session, no MCP server, no settings file, `dontAsk`, the rater's
    /// tools.
    fn read_only_argv(model: &str, effort: &str) -> Vec<String> {
        owned(&[
            "claude",
            "-p",
            "--model",
            model,
            "--effort",
            effort,
            "--output-format",
            "stream-json",
            "--verbose",
            "--json-schema",
            "<schema>",
            "--max-budget-usd",
            "1.00",
            "--no-session-persistence",
            "--strict-mcp-config",
            "--setting-sources",
            "",
            "--settings",
            r#"{"disableAllHooks":true}"#,
            "--permission-mode",
            "dontAsk",
            "--tools",
            "Read,Grep,Glob",
            "--disallowedTools",
            "Bash",
        ])
    }

    /// Task 6: the rater on the default settings runs on `c2/high` (`sonnet`, `high`) with
    /// its one-dollar cap, at the `facts` rung (it ran on `opus` with no effort and no cap
    /// before).
    #[test]
    fn the_rater_argv_on_the_defaults_is_sonnet_high_with_a_one_dollar_cap() {
        assert_eq!(rater_argv("<schema>"), read_only_argv("sonnet", "high"));
    }

    #[test]
    fn the_qa_author_passes_c2_medium_and_a_one_dollar_cap() {
        assert_eq!(qa_argv("<schema>"), read_only_argv("sonnet", "medium"));
    }

    #[test]
    fn the_design_check_passes_c3_medium_and_a_one_dollar_cap() {
        let expected = owned(&[
            "claude",
            "-p",
            "--model",
            "opus",
            "--effort",
            "medium",
            "--output-format",
            "stream-json",
            "--verbose",
            "--max-budget-usd",
            "1.00",
            "--no-session-persistence",
            "--strict-mcp-config",
            "--setting-sources",
            "",
            "--settings",
            r#"{"disableAllHooks":true}"#,
            "--permission-mode",
            "dontAsk",
            "--tools",
            "Read,Bash",
            "--allowedTools",
            "Read",
            "Bash(gh pr view:*)",
            "Bash(gh pr diff:*)",
        ]);
        assert_eq!(
            AGENT.argv(&design_check::check_call(
                &crate::domain::repo_settings::RepoSettings::defaults().bounds(),
            )),
            expected
        );
    }

    fn tools() -> HostTools {
        HostTools {
            claude: PathBuf::from("/home/reviewer-a/.local/bin/claude"),
            git: Some(PathBuf::from("/usr/bin/git")),
            gh: Some(PathBuf::from("/opt/gh/bin/gh")),
            path: [
                "/usr/local/bin",
                "/opt/gh/bin",
                "/usr/bin",
                "",
                "node_modules/.bin",
                "/bin",
                "/home/reviewer-a/.local/bin",
            ]
            .map(PathBuf::from)
            .into(),
            home: PathBuf::from("/home/reviewer-a/"),
        }
    }

    /// Each env whole: the `PATH`, the advisor off and the effort variable unset (Task 6),
    /// and without the `gh` login an unmade `gh` config and no token.
    #[test]
    fn each_env_is_pinned_whole() {
        let read_only = AgentEnv {
            env: BTreeMap::from([
                (
                    "PATH".to_owned(),
                    "/home/reviewer-a/.local/bin:/usr/bin:/usr/local/bin:/bin".to_owned(),
                ),
                (
                    "CLAUDE_CODE_DISABLE_ADVISOR_TOOL".to_owned(),
                    "1".to_owned(),
                ),
                (
                    "GH_CONFIG_DIR".to_owned(),
                    "/home/reviewer-a/.local/share/jarvis-app/no-gh-config".to_owned(),
                ),
            ]),
            env_remove: owned(&[
                "CLAUDE_CODE_EFFORT_LEVEL",
                "GH_TOKEN",
                "GITHUB_TOKEN",
                "GH_ENTERPRISE_TOKEN",
                "GITHUB_ENTERPRISE_TOKEN",
            ]),
        };
        assert_eq!(rating_env(&tools()), read_only);
        let with_gh = AgentEnv {
            env: BTreeMap::from([
                (
                    "PATH".to_owned(),
                    "/home/reviewer-a/.local/bin:/usr/bin:/opt/gh/bin:/usr/local/bin:/bin"
                        .to_owned(),
                ),
                (
                    "CLAUDE_CODE_DISABLE_ADVISOR_TOOL".to_owned(),
                    "1".to_owned(),
                ),
            ]),
            env_remove: owned(&["CLAUDE_CODE_EFFORT_LEVEL"]),
        };
        assert_eq!(AGENT.env(&ToolPolicy::design_check(), &tools()), with_gh);
    }

    /// The lock of a session on a host whose home is `/home/u`.
    fn lock() -> SessionLock {
        SessionLock::on_host(&PathBuf::from("/home/u"))
    }

    /// F2 and D3 (P1 Task 8): a session's settings hold today's env, the git setting that
    /// turns every push to GitHub into a helper that does not exist, an unmade `gh` config
    /// and empty tokens, and the deny rules (F1: a layer, not the boundary).
    #[test]
    fn the_session_settings_hold_the_push_lock_and_the_gh_sign_out() {
        let settings: serde_json::Value = serde_json::from_str(&AGENT.session_settings(
            Some(Tier::new(ModelClass::C2, Effort::High)),
            &lock(),
            &[],
            &[],
            AgentHooks::Off,
        ))
        .unwrap();
        assert_eq!(
            settings,
            json!({
                "disableAllHooks": true,
                "env": {
                    "CLAUDE_CODE_DISABLE_ADVISOR_TOOL": "1",
                    "CLAUDE_CODE_EFFORT_LEVEL": "high",
                    "GIT_CONFIG_COUNT": "5",
                    "GIT_CONFIG_KEY_0": "url.jarvis-no-push://blocked/.pushInsteadOf",
                    "GIT_CONFIG_VALUE_0": "git@github.com:",
                    "GIT_CONFIG_KEY_1": "url.jarvis-no-push://blocked/.pushInsteadOf",
                    "GIT_CONFIG_VALUE_1": "https://github.com/",
                    "GIT_CONFIG_KEY_2": "url.jarvis-no-push://blocked/.pushInsteadOf",
                    "GIT_CONFIG_VALUE_2": "ssh://git@github.com/",
                    "GIT_CONFIG_KEY_3": "url.jarvis-no-push://blocked/.pushInsteadOf",
                    "GIT_CONFIG_VALUE_3": "git://github.com/",
                    "GIT_CONFIG_KEY_4": "url.jarvis-no-push://blocked/.pushInsteadOf",
                    "GIT_CONFIG_VALUE_4": "http://github.com/",
                    "GH_CONFIG_DIR": "/home/u/.local/share/jarvis-app/no-gh-config",
                    "GH_TOKEN": "",
                    "GITHUB_TOKEN": "",
                    "GH_ENTERPRISE_TOKEN": "",
                    "GITHUB_ENTERPRISE_TOKEN": "",
                },
                "permissions": {
                    "allow": [],
                    "deny": [
                        "Bash(git push:*)",
                        "Bash(gh pr:*)",
                        "Bash(gh issue:*)",
                        "Bash(gh api:*)",
                        "Bash(gh repo:*)",
                        "Bash(git log *--output*)",
                        "Bash(git diff *--output*)",
                        "Bash(git show *--output*)",
                        "Bash(git stash *--output*)",
                    ],
                },
            })
        );
    }

    /// P3 Task 10, D15, F3: `git log`, `git diff` and `git show` take `--output=<path>` and
    /// write that file, also outside the worktree; every session denies it, whatever its
    /// allow rules (a deny rule wins), while a plain `git log` still runs.
    #[test]
    fn every_session_denies_git_output() {
        for allow in [
            Vec::new(),
            vec!["Bash(git log:*)".to_owned(), "Bash(git diff:*)".to_owned()],
        ] {
            let settings: serde_json::Value = serde_json::from_str(&AGENT.session_settings(
                None,
                &lock(),
                &allow,
                &[],
                AgentHooks::Off,
            ))
            .unwrap();
            let deny = settings["permissions"]["deny"].as_array().unwrap();
            for rule in [
                "Bash(git log *--output*)",
                "Bash(git diff *--output*)",
                "Bash(git show *--output*)",
                "Bash(git stash *--output*)",
            ] {
                assert!(deny.iter().any(|d| d == rule), "{rule} in {deny:?}");
            }
            assert!(
                !deny.iter().any(|d| d == "Bash(git log:*)"),
                "plain git log runs"
            );
        }
    }

    /// Issue #107: a session with the agent tool's hooks on names no hooks key (the user's
    /// settings decide); off, `disableAllHooks` is true beside the env and the permissions.
    #[test]
    fn a_session_turns_the_hooks_off_unless_they_are_on() {
        let settings = |hooks| {
            serde_json::from_str::<serde_json::Value>(&AGENT.session_settings(
                None,
                &lock(),
                &[],
                &[],
                hooks,
            ))
            .unwrap()
        };
        assert_eq!(settings(AgentHooks::Off)["disableAllHooks"], true);
        let on = settings(AgentHooks::On);
        assert_eq!(on.get("disableAllHooks"), None);
        assert_eq!(on["permissions"]["deny"][0], "Bash(git push:*)");
    }

    /// Issue #107: every one-shot `-p` call runs with the agent tool's hooks off, as one
    /// `--settings` after `--setting-sources ""`, whatever its rung.
    #[test]
    fn every_print_call_turns_the_hooks_off() {
        for tools in [
            ToolPolicy::read_only(),
            ToolPolicy::github_reads(),
            ToolPolicy::no_tools(),
        ] {
            let argv = AGENT.argv(&AgentCall {
                tools,
                ..default_rater_call("<schema>")
            });
            let at = argv.iter().position(|arg| arg == "--settings").unwrap();
            assert_eq!(argv[at - 2..at], ["--setting-sources", ""]);
            assert_eq!(argv[at + 1], r#"{"disableAllHooks":true}"#);
            assert_eq!(argv.iter().filter(|arg| *arg == "--settings").count(), 1);
        }
    }

    /// An adopted Worker's copy has no Tier: no effort, the lock all the same.
    #[test]
    fn a_session_without_a_tier_keeps_the_lock() {
        let settings: serde_json::Value =
            serde_json::from_str(&AGENT.session_settings(None, &lock(), &[], &[], AgentHooks::Off))
                .unwrap();
        assert_eq!(settings["env"].get("CLAUDE_CODE_EFFORT_LEVEL"), None);
        assert_eq!(settings["env"]["GIT_CONFIG_COUNT"], "5");
        assert_eq!(settings["permissions"]["deny"][0], "Bash(git push:*)");
    }

    /// P2 Task 5, F2: the allow list's rules go in `permissions.allow` beside the deny rules,
    /// which win over any of them (a `git push` entry still meets `Bash(git push:*)`).
    #[test]
    fn the_session_settings_allow_the_rules_beside_the_deny_list() {
        let rules = [
            "Bash(npm run lint:*)".to_owned(),
            "Bash(git push:*)".to_owned(),
        ];
        let settings: serde_json::Value = serde_json::from_str(&AGENT.session_settings(
            None,
            &lock(),
            &rules,
            &[],
            AgentHooks::Off,
        ))
        .unwrap();
        assert_eq!(
            settings["permissions"]["allow"],
            json!(["Bash(npm run lint:*)", "Bash(git push:*)"])
        );
        assert_eq!(settings["permissions"]["deny"][0], "Bash(git push:*)");
    }

    /// Ruling R23: a check command (Task 9) takes the same lock as a map and a list: the
    /// session's env minus the tokens it can only blank, which a command unsets instead.
    #[test]
    fn a_command_takes_the_lock_as_env_and_env_remove() {
        let lock = lock();
        assert_eq!(
            lock.env().get("GH_CONFIG_DIR").map(String::as_str),
            Some("/home/u/.local/share/jarvis-app/no-gh-config")
        );
        assert_eq!(
            lock.env().get("GIT_CONFIG_COUNT").map(String::as_str),
            Some("5")
        );
        assert_eq!(
            lock.env_remove(),
            [
                "GH_TOKEN",
                "GITHUB_TOKEN",
                "GH_ENTERPRISE_TOKEN",
                "GITHUB_ENTERPRISE_TOKEN"
            ]
        );
        for token in lock.env_remove() {
            assert!(!lock.env().contains_key(&token), "{token}");
        }
    }

    /// The session's `gh` config is the rater's: one unmade folder per host, so `gh` finds no
    /// login in either.
    #[test]
    fn the_session_and_the_rater_share_the_unmade_gh_config() {
        let rater = rating_env(&tools());
        let home = tools().home;
        assert_eq!(
            SessionLock::on_host(&home).env().get("GH_CONFIG_DIR"),
            rater.env.get("GH_CONFIG_DIR")
        );
    }

    /// U13 and fact 8: every call the app starts, whatever its rung, turns the advisor off and
    /// unsets `CLAUDE_CODE_EFFORT_LEVEL`, which would win over `--effort`.
    #[test]
    fn every_agent_env_unsets_the_effort_variable_and_turns_the_advisor_off() {
        let calls = [
            ("facts", default_rater_call("<schema>").tools),
            ("github", ToolPolicy::github_reads()),
            ("full", ToolPolicy::full()),
            (
                "qa author",
                qa_call(&crate::domain::repo_settings::RepoSettings::defaults().bounds()).tools,
            ),
            (
                "design check",
                design_check::check_call(
                    &crate::domain::repo_settings::RepoSettings::defaults().bounds(),
                )
                .tools,
            ),
            ("judge", ToolPolicy::no_tools()),
        ];
        for (rung, policy) in calls {
            let env = AGENT.env(&policy, &tools());
            assert_eq!(
                env.env
                    .get("CLAUDE_CODE_DISABLE_ADVISOR_TOOL")
                    .map(String::as_str),
                Some("1"),
                "{rung}"
            );
            assert!(
                env.env_remove
                    .contains(&"CLAUDE_CODE_EFFORT_LEVEL".to_owned()),
                "{rung}"
            );
            assert!(!env.env.contains_key("CLAUDE_CODE_EFFORT_LEVEL"), "{rung}");
        }
    }

    /// The `facts` rung is today's rater call: `Read`, `Grep`, `Glob`, `Bash` refused, no `gh`
    /// login (an unmade config, the tokens unset).
    #[test]
    fn the_facts_rung_keeps_disallowed_bash_and_no_gh_login() {
        let argv = rater_argv("<schema>");
        let at = argv.iter().position(|arg| arg == "--tools").unwrap();
        assert_eq!(
            argv[at..],
            owned(&["--tools", "Read,Grep,Glob", "--disallowedTools", "Bash"])
        );
        let env = rating_env(&tools());
        assert!(env.env.contains_key("GH_CONFIG_DIR"));
        assert!(env.env_remove.contains(&"GH_TOKEN".to_owned()));
    }

    /// Fact 4 and [C1]: the `github` rung adds `Bash`, allowed only for the three `gh` reads
    /// (no `Read` rule, unlike the design check's), and keeps the host's `gh` login.
    #[test]
    fn the_github_rung_keeps_the_gh_login_and_allows_only_the_three_reads() {
        let call = AgentCall {
            tools: ToolPolicy::github_reads(),
            ..default_rater_call("<schema>")
        };
        let argv = AGENT.argv(&call);
        let at = argv.iter().position(|arg| arg == "--tools").unwrap();
        assert_eq!(
            argv[at..],
            owned(&[
                "--tools",
                "Read,Grep,Glob,Bash",
                "--allowedTools",
                "Bash(gh issue view:*)",
                "Bash(gh pr view:*)",
                "Bash(gh pr diff:*)",
            ])
        );
        let env = AGENT.env(&ToolPolicy::github_reads(), &tools());
        assert!(!env.env.contains_key("GH_CONFIG_DIR"));
        assert_eq!(env.env_remove, owned(&["CLAUDE_CODE_EFFORT_LEVEL"]));
        assert!(env.env["PATH"].contains("/opt/gh/bin"));
    }

    /// Fact 5: the `full` rung adds the web tools and allows `Bash`, `WebFetch` and
    /// `WebSearch` by name, with the `gh` login kept.
    #[test]
    fn the_full_rung_allows_bash_and_the_web_by_name() {
        let call = AgentCall {
            tools: ToolPolicy::full(),
            ..default_rater_call("<schema>")
        };
        let argv = AGENT.argv(&call);
        let at = argv.iter().position(|arg| arg == "--tools").unwrap();
        assert_eq!(
            argv[at..],
            owned(&[
                "--tools",
                "Read,Grep,Glob,Bash,WebFetch,WebSearch",
                "--allowedTools",
                "Bash",
                "WebFetch",
                "WebSearch",
            ])
        );
        let env = AGENT.env(&ToolPolicy::full(), &tools());
        assert!(!env.env.contains_key("GH_CONFIG_DIR"));
    }

    #[test]
    fn the_design_checks_env_keeps_gh_and_its_login() {
        let tools = HostTools {
            claude: PathBuf::from("/opt/claude/bin/claude"),
            git: Some(PathBuf::from("/usr/bin/git")),
            gh: Some(PathBuf::from("/opt/gh/bin/gh")),
            path: vec![PathBuf::from("/opt/gh/bin"), PathBuf::from("/bin")],
            home: PathBuf::from("/home/acme"),
        };
        let env = AGENT.env(&ToolPolicy::design_check(), &tools);
        assert_eq!(env.env["PATH"], "/opt/claude/bin:/usr/bin:/opt/gh/bin:/bin");
        assert!(!env.env.contains_key("GH_CONFIG_DIR"));
        assert_eq!(env.env_remove, owned(&["CLAUDE_CODE_EFFORT_LEVEL"]));
    }

    #[test]
    fn an_effort_and_a_budget_take_their_places_in_the_one_order() {
        let call = AgentCall {
            class: ModelClass::C4,
            effort: Some(Effort::Max),
            budget: Some(UsdCap { cents: 205 }),
            ..default_rater_call("<schema>")
        };
        let mut expected = read_only_argv("fable", "max");
        let at = expected.iter().position(|arg| arg == "1.00").unwrap();
        "2.05".clone_into(&mut expected[at]);
        assert_eq!(AGENT.argv(&call), expected);
        // No effort passes no `--effort`, no cap no `--max-budget-usd`.
        let bare = AGENT.argv(&AgentCall {
            effort: None,
            budget: None,
            ..call
        });
        assert!(!bare.contains(&"--effort".to_owned()), "{bare:?}");
        assert!(!bare.contains(&"--max-budget-usd".to_owned()), "{bare:?}");
    }

    #[test]
    fn no_tools_is_an_empty_tools_list_and_no_rule() {
        let call = AgentCall {
            tools: ToolPolicy::no_tools(),
            ..default_rater_call("<schema>")
        };
        let argv = AGENT.argv(&call);
        assert_eq!(argv[argv.len() - 2..], ["--tools", ""]);
        assert_eq!(
            AGENT.env(&ToolPolicy::no_tools(), &tools()),
            rating_env(&tools())
        );
    }

    /// A `rate_limit_event` line in claim 10's shape.
    fn event(five_hour: f64, seven_day: f64) -> String {
        json!({
            "type": "rate_limit_event",
            "rate_limit_info": {
                "status": "allowed", "rateLimitType": "five_hour", "overageStatus": "rejected",
                "unifiedWindows": {
                    "five_hour": {
                        "utilization": five_hour, "resetsAt": 1_762_430_400, "status": "allowed"
                    },
                    "seven_day": {
                        "utilization": seven_day, "resetsAt": 1_762_948_800, "status": "allowed"
                    }
                }
            },
            "uuid": "e1", "session_id": "s1"
        })
        .to_string()
    }

    fn result_line() -> String {
        json!({
            "type": "result", "subtype": "success", "is_error": false, "result": "rated",
            "structured_output": {"n": 101}, "total_cost_usd": 0.02, "permission_denials": [],
            "duration_ms": 1200
        })
        .to_string()
    }

    fn window(percent: u64, resets_s: i64) -> UsageWindow {
        UsageWindow {
            used_percentage: percent.into(),
            resets_at: Timestamp::from_epoch_millis(resets_s * 1000),
        }
    }

    fn read(stdout: &str) -> AgentOutput {
        AGENT.read_output(stdout)
    }

    #[test]
    fn read_output_takes_the_result_and_the_last_windows() {
        let stdout = format!(
            "{}\n{}\n{}\n{}\n",
            json!({"type": "system", "subtype": "init"}),
            event(0.10, 0.05),
            event(0.42, 0.17),
            result_line()
        );
        let output = read(&stdout);
        let result = output.result.unwrap();
        assert_eq!(result.structured, Some(json!({"n": 101})));
        assert_eq!(result.cost_usd, Some(0.02));
        assert_eq!(result.subtype.as_deref(), Some("success"));
        assert_eq!(result.duration_ms, Some(1200));
        assert!(!result.is_error);
        assert_eq!(
            output.windows,
            Some(UsageWindows {
                five_hour: Some(window(42, 1_762_430_400)),
                seven_day: Some(window(17, 1_762_948_800)),
            })
        );
        assert_eq!(output.model_id, None);
    }

    /// claude 2.1.318's init line names the model's real id (and no effort); the test set reads
    /// it from a stream with no event too.
    #[test]
    fn the_init_lines_model_is_the_model_id() {
        let init = json!({"type": "system", "subtype": "init", "model": "claude-haiku-5-5"});
        let stdout = format!("{init}\n{}\n{}\n", event(0.42, 0.17), result_line());
        assert_eq!(read(&stdout).model_id.as_deref(), Some("claude-haiku-5-5"));
        let bare = read(&format!("{init}\n{}\n", result_line()));
        assert_eq!(
            (bare.model_id.as_deref(), bare.windows),
            (Some("claude-haiku-5-5"), None)
        );
        // An empty model names no id: `workspace.usage` then shows the call's model word.
        let unnamed = json!({"type": "system", "subtype": "init", "model": ""});
        assert_eq!(
            read(&format!("{unnamed}\n{init}\n")).model_id.as_deref(),
            Some("claude-haiku-5-5")
        );
        assert_eq!(read(&format!("{unnamed}\n")).model_id, None);
    }

    /// A call the cost cap ended (fact 2: exit 1, `is_error`, no `structured_output`) reads as
    /// such, by the CLI's own word, which no rule outside the seam names.
    #[test]
    fn a_budget_stop_reads_as_stopped_at_the_cost_cap() {
        let stop = json!({
            "type": "result", "subtype": "error_max_budget_usd", "is_error": true,
            "total_cost_usd": 0.049
        });
        assert!(
            read(&format!("{stop}\n"))
                .result
                .unwrap()
                .stopped_at_cost_cap()
        );
        let other =
            json!({"type": "result", "subtype": "error_during_execution", "is_error": true});
        assert!(
            !read(&format!("{other}\n"))
                .result
                .unwrap()
                .stopped_at_cost_cap()
        );
        assert!(!read(&result_line()).result.unwrap().stopped_at_cost_cap());
    }

    /// The tokens of a call: every `*_tokens` count of its `usage`, summed; none without one.
    #[test]
    fn the_tokens_are_every_tokens_count_of_the_usage() {
        let line = json!({
            "type": "result", "is_error": false,
            "usage": {
                "input_tokens": 100, "output_tokens": 20, "cache_read_input_tokens": 5,
                "service_tier": "standard", "server_tool_use": {"web_search_requests": 1}
            }
        });
        assert_eq!(read(&format!("{line}\n")).result.unwrap().tokens(), 125);
        assert_eq!(read(&result_line()).result.unwrap().tokens(), 0);
    }

    /// "No rule" has one form, whatever the tools.
    #[test]
    fn no_tools_names_no_rule() {
        assert_eq!(ToolPolicy::no_tools().rule, ToolRule::None);
    }

    /// Spec §8.7: the percent is floored, so a rounding never asks a card early; the float's own
    /// error never floors a whole percent one below ([C8]'s 0.47 and 0.26 among them).
    #[test]
    fn a_59_6_percent_reads_59() {
        for (fraction, percent) in [
            (0.596, 59),
            (0.47, 47),
            (0.26, 26),
            (0.58, 58),
            (0.29, 29),
            (0.999, 99),
            (1.0, 100),
            (1.07, 100),
        ] {
            let windows = read(&format!("{}\n", event(fraction, fraction)))
                .windows
                .unwrap();
            assert_eq!(
                windows.seven_day,
                Some(window(percent, 1_762_948_800)),
                "{fraction}"
            );
        }
    }

    /// [C8], claude 2.1.323: the probe's one `rate_limit_event`, whole. It names the week alone:
    /// a full reading, with no five hours.
    #[test]
    fn a_reading_with_seven_day_alone_is_a_reading() {
        let line = r#"{"type":"rate_limit_event","rate_limit_info":{"status":"allowed","resetsAt":1795089600,"rateLimitType":"seven_day","overageStatus":"rejected","overageDisabledReason":"out_of_credits","isUsingOverage":false,"unifiedWindows":{"seven_day":{"utilization":0.47,"resetsAt":1795089600,"status":"allowed"}}}}"#;
        assert_eq!(
            read(&format!("{line}\n")).windows,
            Some(UsageWindows {
                five_hour: None,
                seven_day: Some(window(47, 1_795_089_600)),
            })
        );
    }

    /// [C8]: a call on the top class adds `seven_day_overage_included`. A window key the reader
    /// does not name is ignored, never a parse failure; the rules read `seven_day` and
    /// `five_hour` only.
    #[test]
    fn an_unknown_window_key_is_ignored() {
        let line = r#"{"type":"rate_limit_event","rate_limit_info":{"status":"allowed","resetsAt":1795089600,"rateLimitType":"seven_day","overageStatus":"rejected","isUsingOverage":false,"unifiedWindows":{"seven_day":{"utilization":0.47,"resetsAt":1795089600,"status":"allowed"},"seven_day_overage_included":{"utilization":0.26,"resetsAt":1795089600,"status":"allowed"}}}}"#;
        assert_eq!(
            read(&format!("{line}\n")).windows,
            Some(UsageWindows {
                five_hour: None,
                seven_day: Some(window(47, 1_795_089_600)),
            })
        );
    }

    /// Spec §8.7: a call that ends at its rate limit (`status` `rejected`) reads the window its
    /// `rateLimitType` names as used up, at that window's reset: the probe's reading of 100 %.
    #[test]
    fn a_rejected_window_reads_as_used_up() {
        let rejected = |kind: &str| {
            json!({
                "type": "rate_limit_event",
                "rate_limit_info": {
                    "status": "rejected", "rateLimitType": kind, "resetsAt": 1_762_948_800,
                    "unifiedWindows": {
                        "five_hour": {"utilization": 0.4, "resetsAt": 1_762_430_400},
                        "seven_day": {"utilization": 0.9, "resetsAt": 1_762_948_800}
                    }
                }
            })
            .to_string()
        };
        let week = read(&format!("{}\n", rejected("seven_day")))
            .windows
            .unwrap();
        assert_eq!(
            (week.five_hour, week.seven_day),
            (
                Some(window(40, 1_762_430_400)),
                Some(window(100, 1_762_948_800))
            )
        );
        let five = read(&format!("{}\n", rejected("five_hour")))
            .windows
            .unwrap();
        assert_eq!(
            (five.five_hour, five.seven_day),
            (
                Some(window(100, 1_762_430_400)),
                Some(window(90, 1_762_948_800))
            )
        );
        // A type that names neither window fails closed: the week reads 100, whatever week the
        // event named; an `allowed` event of that type changes nothing.
        let other = rejected("weekly_other");
        assert_eq!(
            read(&format!("{other}\n")).windows.unwrap().seven_day,
            Some(window(100, 1_762_948_800))
        );
        let allowed = other.replace("\"rejected\"", "\"allowed\"");
        assert_eq!(
            read(&format!("{allowed}\n")).windows.unwrap().seven_day,
            Some(window(90, 1_762_948_800))
        );
        // A rejected event naming no window of its own: the week, at the event's reset.
        let bare = json!({
            "type": "rate_limit_event",
            "rate_limit_info": {"status": "rejected", "resetsAt": 1_762_948_800}
        });
        assert_eq!(
            read(&format!("{bare}\n")).windows.unwrap().seven_day,
            Some(window(100, 1_762_948_800))
        );
    }

    /// Whole-branch review M13: one malformed window (a utilization that is no number) is no
    /// window, never a lost event: the other window still reads, and a `rejected` event still
    /// reads the week as used up (the rule fails closed, not open).
    #[test]
    fn a_malformed_window_drops_only_that_window() {
        let line = |status: &str| {
            json!({
                "type": "rate_limit_event",
                "rate_limit_info": {
                    "status": status, "rateLimitType": "seven_day", "resetsAt": 1_762_948_800,
                    "unifiedWindows": {
                        "five_hour": {"utilization": "high", "resetsAt": 1_762_430_400},
                        "seven_day": {"utilization": 0.9, "resetsAt": 1_762_948_800}
                    }
                }
            })
            .to_string()
        };
        let allowed = read(&format!("{}\n", line("allowed"))).windows.unwrap();
        assert_eq!(
            (allowed.five_hour, allowed.seven_day),
            (None, Some(window(90, 1_762_948_800)))
        );
        let rejected = read(&format!("{}\n", line("rejected"))).windows.unwrap();
        assert_eq!(rejected.seven_day, Some(window(100, 1_762_948_800)));
        // A week that does not read, at its limit: still used up, at the event's reset.
        let broken = line("rejected").replace("0.9", "\"most\"");
        assert_eq!(
            read(&format!("{broken}\n")).windows.unwrap().seven_day,
            Some(window(100, 1_762_948_800))
        );
    }

    /// The Task 11 review: a stream cut short (no result line, or half of one) keeps its
    /// windows beside the reason.
    #[test]
    fn read_output_keeps_the_windows_of_a_call_cut_short() {
        for stdout in [
            format!("{}\n", event(1.0, 0.5)),
            format!("{}\n{{\"type\":\"result\",\"is_er", event(1.0, 0.5)),
        ] {
            let output = read(&stdout);
            assert!(output.result.is_err(), "{stdout}");
            assert_eq!(
                output.windows.unwrap().five_hour,
                Some(window(100, 1_762_430_400)),
                "{stdout}"
            );
        }
    }

    /// The Task 11 review: a float `resetsAt` is read, truncated to the second, and does not
    /// drop the event.
    #[test]
    fn a_float_resets_at_is_truncated_to_the_second() {
        let line = event(0.42, 0.17).replace("1762430400", "1762430400.9");
        assert!(line.contains("1762430400.9"), "{line}");
        let output = read(&format!("{line}\n{}\n", result_line()));
        assert_eq!(
            output.windows.unwrap().five_hour,
            Some(window(42, 1_762_430_400))
        );
    }

    #[test]
    fn a_stream_without_an_event_gives_no_windows() {
        let output = read(&format!("{}\n", result_line()));
        assert_eq!(output.result.unwrap().text.as_deref(), Some("rated"));
        assert_eq!(output.windows, None);
        // An event that names neither window is none either.
        let bare = json!({"type": "rate_limit_event", "rate_limit_info": {"status": "allowed"}});
        assert_eq!(read(&format!("{bare}\n{}\n", result_line())).windows, None);
    }

    #[test]
    fn a_stream_whose_last_line_is_no_result_object_is_refused() {
        let cut = format!("{}\n{{\"type\":\"result\",\"is_er", event(0.4, 0.1));
        let reason = read(&cut).result.unwrap_err();
        assert!(reason.starts_with("the result is not JSON:"), "{reason}");
        assert_eq!(
            read(&format!("{}\n", event(0.4, 0.1))).result.unwrap_err(),
            "the stream ends with no result line"
        );
        assert_eq!(
            read("").result.unwrap_err(),
            "the stream ends with no result line"
        );
    }

    #[test]
    fn a_result_object_needs_is_error() {
        let reason = read("{\"type\":\"result\",\"result\":\"x\"}\n")
            .result
            .unwrap_err();
        assert!(reason.starts_with("the result is not JSON:"), "{reason}");
    }

    /// A field the engine only passes on never refuses a line.
    #[test]
    fn an_odd_subtype_or_duration_keeps_the_result() {
        let line = json!({"type": "result", "is_error": false, "subtype": 7, "duration_ms": "x"});
        let result = read(&format!("{line}\n")).result.unwrap();
        assert_eq!((result.subtype, result.duration_ms), (None, None));
    }

    /// A real 2.1.319 stream's tail under a desktop session's `CLAUDE_CODE_ENTRYPOINT`: the
    /// classifier's `post_turn_summary`, the result, and its `task_summary` idle clear.
    fn summaries_around(result: &str) -> String {
        let summary = json!({
            "type": "system", "subtype": "post_turn_summary", "summarizes_uuid": "a1",
            "status_category": "completed", "status_detail": "rated", "needs_action": "",
            "uuid": "u1", "session_id": "s1"
        });
        let clear = json!({
            "type": "system", "subtype": "task_summary", "detail": null,
            "uuid": "u2", "session_id": "s1"
        });
        format!("{}\n{summary}\n{result}\n{clear}\n", event(0.42, 0.17))
    }

    #[test]
    fn read_output_takes_a_result_line_before_a_task_summary() {
        let output = read(&summaries_around(&result_line()));
        assert_eq!(output.result.unwrap().structured, Some(json!({"n": 101})));
        assert_eq!(
            output.windows.unwrap().five_hour,
            Some(window(42, 1_762_430_400))
        );
    }

    /// A line of another `type` that holds the word lower down is no result line.
    #[test]
    fn only_a_lines_own_type_makes_it_the_result_line() {
        let assistant =
            json!({"type": "assistant", "message": {"type": "result", "is_error": false}});
        assert_eq!(
            read(&format!("{assistant}\n")).result.unwrap_err(),
            "the stream ends with no result line"
        );
    }

    /// A `result` line that is no result object stays a refusal, whatever follows it.
    #[test]
    fn a_result_line_without_is_error_is_refused_under_a_later_line() {
        let reason = read(&summaries_around(r#"{"type":"result","result":"x"}"#))
            .result
            .unwrap_err();
        assert!(reason.starts_with("the result is not JSON:"), "{reason}");
    }

    /// `workspace.usage` from a call: its model word and effort, the init line's id (else the word).
    #[test]
    fn agent_seen_names_the_calls_model_and_effort() {
        let call = AgentCall {
            class: ModelClass::C1,
            effort: Some(Effort::Low),
            ..default_rater_call("<schema>")
        };
        let init = json!({"type": "system", "subtype": "init", "model": "claude-haiku-5-5"});
        let seen = |stdout: &str| seen_with(&call, &read(stdout), None);
        let agent = |model_id: &str| WorkOutcome::Agent {
            model: "haiku".to_owned(),
            model_id: model_id.to_owned(),
            effort: Some("low".to_owned()),
            five_hour: Some(window(42, 1_762_430_400)),
            seven_day: Some(window(17, 1_762_948_800)),
            spent: None,
        };
        assert_eq!(
            seen(&format!("{init}\n{}\n", event(0.42, 0.17))),
            Some(agent("claude-haiku-5-5"))
        );
        assert_eq!(
            seen(&format!("{}\n", event(0.42, 0.17))),
            Some(agent("haiku"))
        );
        // A call with no effort names none.
        let WorkOutcome::Agent { effort, .. } = seen_with(
            &AgentCall {
                effort: None,
                ..default_rater_call("<schema>")
            },
            &read(&format!("{}\n", event(0.42, 0.17))),
            None,
        )
        .unwrap() else {
            panic!("no Agent");
        };
        assert_eq!(effort, None);
        // No event, no Agent: the model id alone is no reading of the account.
        assert_eq!(seen(&format!("{init}\n{}\n", result_line())), None);
    }

    /// Issue #96: a call whose stream names no window still carries its tokens (an Agent with no
    /// window), a call with neither is none, and two calls of one try loop sum their tokens and
    /// keep the windows of the call that read some.
    #[test]
    fn a_call_with_no_window_carries_its_tokens_and_two_calls_sum() {
        use super::seen_after;
        use crate::domain::flow_step::BuiltInStep;
        use crate::domain::ids::ItemId;
        use crate::domain::token_use::Spent;
        let call = default_rater_call("<schema>");
        let spent = |tokens| Spent {
            item: ItemId::new("acme-demo-7").unwrap(),
            step: BuiltInStep::Rate,
            tokens,
        };
        let bare = format!("{}\n", result_line());
        let windowed = format!("{}\n", event(0.42, 0.17));
        assert_eq!(seen_with(&call, &read(&bare), None), None);

        let later = seen_with(&call, &read(&bare), Some(spent(400))).unwrap();
        let earlier = seen_with(&call, &read(&windowed), Some(spent(600))).unwrap();
        let WorkOutcome::Agent {
            five_hour,
            spent: carried,
            ..
        } = &later
        else {
            panic!("no Agent");
        };
        assert_eq!(five_hour, &None);
        assert_eq!(carried.as_ref().map(|spent| spent.tokens), Some(400));

        let WorkOutcome::Agent {
            five_hour,
            spent: carried,
            ..
        } = seen_after(Some(later), Some(earlier)).unwrap()
        else {
            panic!("no Agent");
        };
        assert_eq!(five_hour, Some(window(42, 1_762_430_400)));
        assert_eq!(carried.map(|spent| spent.tokens), Some(1000));
    }

    /// The flags of a `claude -p` call's reach: after this seam, only `cli_agent` names them in
    /// `domain/`'s rules (a test module may name them, to pin an argv). `relay.rs` is a
    /// Worker's `--bg --resume` argv (`relay_argv`'s `--allowedTools <rule>`): Workers stay
    /// Claude-only, outside the seam (spec §6). `review.rs` names gemini's own `-p` (a command
    /// reviewer's preset, fact F4).
    #[test]
    fn no_rule_outside_cli_agent_names_a_print_flag() {
        let flags = [
            "\"-p\"",
            "\"--json-schema\"",
            "\"--max-budget-usd\"",
            "\"--setting-sources\"",
            "\"--tools\"",
            "\"--allowedTools\"",
            "\"--disallowedTools\"",
        ];
        let mut named = Vec::new();
        for (file, text) in crate::domain::examples::domain_rule_texts() {
            if file == "cli_agent.rs" {
                continue;
            }
            for flag in flags {
                let worker_rule = file == "relay.rs" && flag == "\"--allowedTools\"";
                // The gemini preset's own `-p` (fact F4): a command reviewer's argv, not claude's.
                let gemini_preset = file == "review.rs" && flag == "\"-p\"";
                if text.contains(flag) && !worker_rule && !gemini_preset {
                    named.push(format!("{file}: {flag}"));
                }
            }
        }
        named.sort();
        assert_eq!(named, Vec::<String>::new());
    }

    #[test]
    fn the_argv_ends_with_a_flag_value_and_holds_no_prompt() {
        let schema = rating_schema();
        let argv = rater_argv(&schema);
        assert_eq!(argv.last().map(String::as_str), Some("Bash"));
        assert!(argv.iter().all(|arg| !arg.contains('\n')), "{argv:?}");
        let at = argv.iter().position(|arg| arg == "--json-schema").unwrap();
        assert_eq!(argv[at + 1], schema);
    }

    /// Issue #139: the commands a policy's `Bash` may run, read from its rule, so the QA author
    /// is told the automated run's limits from the same rule that holds the run.
    #[test]
    fn the_automated_qa_runs_bash_only_for_npx_and_node_and_a_read_only_call_for_none() {
        assert_eq!(
            ToolPolicy::automated_qa("/w/qa-run-x").bash_commands(),
            ["npx", "node"]
        );
        assert_eq!(ToolPolicy::read_only().bash_commands(), [] as [&str; 0]);
        assert_eq!(
            ToolPolicy::github_reads().bash_commands(),
            ["gh issue view", "gh pr view", "gh pr diff"]
        );
    }

    fn host_tools(gh: &str) -> HostTools {
        HostTools {
            claude: PathBuf::from("/home/reviewer-a/.local/bin/claude"),
            git: Some(PathBuf::from("/usr/bin/git")),
            gh: Some(PathBuf::from(gh)),
            path: [
                "/usr/local/bin",
                "/opt/gh/bin",
                "/usr/bin",
                "/bin",
                "/home/reviewer-a/.local/bin",
            ]
            .map(PathBuf::from)
            .into(),
            home: PathBuf::from("/home/reviewer-a"),
        }
    }

    #[test]
    fn the_rating_env_sets_an_unmade_gh_config_and_unsets_the_tokens() {
        let env = rating_env(&host_tools("/opt/gh/bin/gh"));
        assert_eq!(
            env.env.get("GH_CONFIG_DIR").map(String::as_str),
            Some("/home/reviewer-a/.local/share/jarvis-app/no-gh-config")
        );
        assert_eq!(
            env.env_remove,
            [
                "CLAUDE_CODE_EFFORT_LEVEL",
                "GH_TOKEN",
                "GITHUB_TOKEN",
                "GH_ENTERPRISE_TOKEN",
                "GITHUB_ENTERPRISE_TOKEN"
            ]
        );
    }

    #[test]
    fn the_rating_path_puts_claude_and_git_first_and_drops_ghs_own_folder() {
        let env = rating_env(&host_tools("/opt/gh/bin/gh"));
        assert_eq!(
            env.env.get("PATH").map(String::as_str),
            Some("/home/reviewer-a/.local/bin:/usr/bin:/usr/local/bin:/bin")
        );
    }

    #[test]
    fn empty_and_relative_path_entries_are_dropped() {
        let mut tools = host_tools("/opt/gh/bin/gh");
        tools.claude = PathBuf::from("bin/claude");
        tools.path = ["", ".", "node_modules/.bin", "/usr/local/bin"]
            .map(PathBuf::from)
            .into();
        let env = rating_env(&tools);
        assert_eq!(
            env.env.get("PATH").map(String::as_str),
            Some("/usr/bin:/usr/local/bin")
        );
    }

    #[test]
    fn a_gh_beside_git_keeps_gits_folder_on_the_path() {
        let env = rating_env(&host_tools("/usr/bin/gh"));
        assert_eq!(
            env.env.get("PATH").map(String::as_str),
            Some("/home/reviewer-a/.local/bin:/usr/bin:/usr/local/bin:/opt/gh/bin:/bin")
        );
    }
}
