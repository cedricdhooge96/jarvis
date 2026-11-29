//! Tool rows (user-flow P5, spec §5.3): the agent tool (Claude Code) and the code host's tool
//! (the GitHub CLI) on one machine, and the two actions that change them, Install and Sign in.
//!
//! An action is no setting and no `Work` (D6): the engine runs it apart from the actor, as
//! `host.test`, at most one per tool and machine, and reports its progress as a live fact,
//! [`ToolAction`], in the machine's snapshot row: no state of its own and no `rev` of its own.
//! This module owns the words, the shapes on the wire and the rules (P5 Task 3): [`may_act`]
//! (no action on a machine that is not ticked, one action per tool and machine at a time),
//! [`redact`] and [`ActionTail`] (no line with a token reaches a tail), [`copy_command`] and
//! [`git_command`] (what the row shows to copy when Jarvis cannot act: Git has no install
//! here, it needs the system's own installer), and the sign-in's (P5 Task 4): the only
//! addresses and code a sign-in may relay ([`sign_in_address`], [`one_time_code`]), the code
//! the user pastes ([`SignInCode::checked`]) and when a sign-in waits for it ([`after_prompt`]).

use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::host::HostConfig;
use super::ids::Timestamp;

/// A tool Jarvis installs and signs in on a machine. Git is no such tool: a machine without it
/// shows the system's own command to copy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum Tool {
    /// The agent tool, Claude Code (`claude`).
    Claude,
    /// The code host's tool, the GitHub CLI (`gh`).
    Gh,
}

/// Which action runs on a tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum ToolActionKind {
    /// Install: the tool's official installer (D8, P5-R15).
    Install,
    /// Sign in: the tool's own sign-in (D7).
    SignIn,
}

/// Where an action is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
#[ts(export)]
pub enum ToolActionState {
    /// It runs (cyan, with motion).
    Running,
    /// A sign-in waits for the code the user pastes (`tool.code`).
    WaitsForCode,
    /// It ended well; the engine probes the machine again.
    Done,
    /// It ended badly (red, with its last lines), or timed out, or was cancelled.
    Failed {
        /// Why, in words.
        reason: String,
    },
}

/// One action on one tool of one machine: a live fact, never stored.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename_all = "camelCase")]
pub struct ToolAction {
    /// The tool.
    pub tool: Tool,
    /// Install or Sign in.
    pub kind: ToolActionKind,
    /// Where it is.
    pub state: ToolActionState,
    /// Its output's last lines, at most [`TAIL_LINES`], each line with a secret dropped.
    pub tail: Vec<String>,
    /// A sign-in's one-time code, which the HUD shows with Copy.
    pub code: Option<String>,
    /// A sign-in's address, which the shell opens in the desktop's browser.
    pub url: Option<String>,
    /// When it started.
    pub started_at: Timestamp,
}

/// The most lines a [`ToolAction`]'s tail keeps.
pub const TAIL_LINES: usize = 20;

/// A code the user pasted for a sign-in (`tool.code`, the helper's `input`): text on the wire,
/// never in a log. Its `Debug` shows its length only, as the helper replies hide a token.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(transparent)]
#[ts(export, type = "string")]
pub struct SignInCode(pub String);

impl std::fmt::Debug for SignInCode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "SignInCode({} chars)", self.0.chars().count())
    }
}

/// The longest code a sign-in takes (C1: Claude's `<code>#<state>` is about a hundred
/// characters; this leaves room and keeps a paste of a whole page out).
const MAX_CODE_CHARS: usize = 1024;

impl SignInCode {
    /// The code as the sign-in reads it: the pasted text trimmed, one line of printable text
    /// of at most [`MAX_CODE_CHARS`] characters (C1: the page's `<code>#<state>`, whole).
    ///
    /// # Errors
    /// Why not, in the HUD's words; the words never hold the code.
    pub fn checked(&self) -> Result<String, String> {
        let code = self.0.trim();
        if code.is_empty() {
            return Err("paste the code from the sign-in page".to_owned());
        }
        if code.chars().any(char::is_control) {
            return Err("the code is one line of text: paste it again".to_owned());
        }
        if code.chars().count() > MAX_CODE_CHARS {
            return Err(format!(
                "the code is over {MAX_CODE_CHARS} characters: paste only the code"
            ));
        }
        Ok(code.to_owned())
    }
}

/// Where a sign-in of `tool` is once its output named its address (`url_known`) (D7, C1,
/// C2): Claude Code's reads the code the sign-in page shows, pasted by the user
/// (`tool.code`); the GitHub CLI's needs no paste (the user types its one-time code in the
/// browser, and it polls).
#[must_use]
pub fn after_prompt(tool: Tool, url_known: bool) -> ToolActionState {
    match tool {
        Tool::Claude if url_known => ToolActionState::WaitsForCode,
        Tool::Claude | Tool::Gh => ToolActionState::Running,
    }
}

/// The GitHub CLI's device address (C2): the one GitHub address a sign-in may name (P5-R13).
pub const GH_DEVICE_URL: &str = "https://github.com/login/device";

/// The host of Claude Code's sign-in address (C1).
const CLAUDE_HOST: &str = "claude.ai";

/// The path of Claude Code's sign-in address (C1); its query is per sign-in.
const CLAUDE_PATH: &str = "/oauth/authorize";

/// Whether `url` is the sign-in address of `tool` (P5-R13, C1, C2): the GitHub CLI's
/// [`GH_DEVICE_URL`] exactly; Claude Code's `https://claude.ai/oauth/authorize` with any query,
/// and nothing else (no port, user, fragment or other path; the text in its parsed form, so a
/// `..` or another spelling is refused). The helper relays only these, and the engine drops any
/// other a helper sends (review I1: a bad ssh machine may send any).
#[must_use]
pub fn sign_in_address(tool: Tool, url: &str) -> bool {
    match tool {
        Tool::Gh => url == GH_DEVICE_URL,
        Tool::Claude => url::Url::parse(url).is_ok_and(|parsed| {
            parsed.scheme() == "https"
                && parsed.host_str() == Some(CLAUDE_HOST)
                && parsed.port().is_none()
                && parsed.username().is_empty()
                && parsed.password().is_none()
                && parsed.path() == CLAUDE_PATH
                && parsed.fragment().is_none()
                && parsed.as_str() == url
        }),
    }
}

/// Whether `code` is a one-time code of the GitHub CLI's shape (C2): `XXXX-XXXX`, capitals and
/// digits.
#[must_use]
pub fn one_time_code(code: &str) -> bool {
    code.len() == 9
        && code.char_indices().all(|(at, c)| {
            if at == 4 {
                c == '-'
            } else {
                c.is_ascii_uppercase() || c.is_ascii_digit()
            }
        })
}

/// Whether a sign-in of `tool` among `actions` waits for the user's code (`tool.code` is
/// `not_found` otherwise).
#[must_use]
pub fn waits_for_code(actions: &[ToolAction], tool: Tool) -> bool {
    actions.iter().any(|action| {
        action.tool == tool
            && action.kind == ToolActionKind::SignIn
            && action.state == ToolActionState::WaitsForCode
    })
}

impl Tool {
    /// Its name in the HUD's words.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Claude => "Claude Code",
            Self::Gh => "the GitHub CLI",
        }
    }
}

impl ToolActionState {
    /// Whether the action still runs: a new action on its tool waits for its end.
    #[must_use]
    pub fn runs(&self) -> bool {
        matches!(self, Self::Running | Self::WaitsForCode)
    }
}

/// A machine's system, as its helper's `hello` names it (`std::env::consts::OS`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Platform {
    /// Linux, WSL included.
    Linux,
    /// macOS.
    Mac,
    /// Windows.
    Windows,
}

impl Platform {
    /// The platform of a helper's `os`; none for another system.
    #[must_use]
    pub fn from_os(os: &str) -> Option<Self> {
        match os {
            "linux" => Some(Self::Linux),
            "macos" => Some(Self::Mac),
            "windows" => Some(Self::Windows),
            _ => None,
        }
    }
}

/// Whether `kind` may start on `tool` of machine `host`, whose actions are `actions` (D4, D6):
/// refused on a machine that is not ticked (Review Focus 1: Jarvis changes nothing there), and
/// while an action on the same tool of that machine runs (one at a time, Review Focus 3).
///
/// # Errors
/// Why not, in the HUD's words.
pub fn may_act(
    host: &HostConfig,
    tool: Tool,
    kind: ToolActionKind,
    actions: &[ToolAction],
) -> Result<(), String> {
    if !host.settings.agents {
        let what = match kind {
            ToolActionKind::Install => "installs nothing",
            ToolActionKind::SignIn => "signs nothing in",
        };
        return Err(format!(
            "agents may not run on {}: Jarvis {what} there",
            host.name
        ));
    }
    if let Some(running) = actions
        .iter()
        .find(|action| action.tool == tool && action.state.runs())
    {
        let what = match running.kind {
            ToolActionKind::Install => "an install",
            ToolActionKind::SignIn => "a sign-in",
        };
        return Err(format!(
            "{} on {}: {what} runs already",
            tool.label(),
            host.name
        ));
    }
    Ok(())
}

#[expect(
    clippy::expect_used,
    reason = "a fixed pattern; the tests compile it on every run"
)]
static SECRET: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"gh[opusr]_[A-Za-z0-9]{20,}|github_pat_|sk-ant-").expect("a valid pattern")
});

/// `line` as a tail keeps it, or none when it holds a secret (a GitHub token, a fine-grained
/// token's prefix, an Anthropic key's prefix): the whole line goes, never only the token.
#[must_use]
pub fn redact(line: &str) -> Option<String> {
    (!SECRET.is_match(line)).then(|| line.to_owned())
}

/// An action's output as its tail: split into lines across the chunks it came in (on `\n`
/// and `\r`, as a progress line rewrites itself), each whole line [`redact`]ed, the last
/// [`TAIL_LINES`] kept. A token split over two chunks is judged as one line.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ActionTail {
    lines: std::collections::VecDeque<String>,
    partial: Vec<u8>,
}

impl ActionTail {
    /// Adds a chunk of output.
    pub fn push(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            if byte == b'\n' || byte == b'\r' {
                self.end_line();
            } else {
                self.partial.push(byte);
            }
        }
    }

    /// Ends the line not yet ended (the output's end).
    pub fn finish(&mut self) {
        self.end_line();
    }

    /// The kept lines, oldest first.
    #[must_use]
    pub fn lines(&self) -> Vec<String> {
        self.lines.iter().cloned().collect()
    }

    fn end_line(&mut self) {
        let bytes = std::mem::take(&mut self.partial);
        let text = String::from_utf8_lossy(&bytes);
        if text.trim().is_empty() {
            return;
        }
        if let Some(line) = redact(&text) {
            self.lines.push_back(line);
            while self.lines.len() > TAIL_LINES {
                self.lines.pop_front();
            }
        }
    }
}

/// What a tool row shows to copy when Jarvis does not run the action itself (a machine the
/// recipe has none for, a sign-in that cannot finish there): the tool's own command, as C4
/// and C2 found them.
#[must_use]
pub fn copy_command(tool: Tool, kind: ToolActionKind, os: Platform) -> String {
    match (tool, kind, os) {
        (Tool::Claude, ToolActionKind::Install, Platform::Linux | Platform::Mac) => {
            "curl -fsSL https://claude.ai/install.sh | bash".to_owned()
        }
        (Tool::Claude, ToolActionKind::Install, Platform::Windows) => {
            "irm https://claude.ai/install.ps1 | iex".to_owned()
        }
        (Tool::Gh, ToolActionKind::Install, Platform::Linux) => "sudo apt install gh".to_owned(),
        (Tool::Gh, ToolActionKind::Install, Platform::Mac) => "brew install gh".to_owned(),
        (Tool::Gh, ToolActionKind::Install, Platform::Windows) => {
            "winget install --id GitHub.cli".to_owned()
        }
        (Tool::Claude, ToolActionKind::SignIn, _) => "claude auth login --claudeai".to_owned(),
        (Tool::Gh, ToolActionKind::SignIn, _) => {
            "gh auth login --hostname github.com --web --git-protocol https --skip-ssh-key \
             --scopes project"
                .to_owned()
        }
    }
}

/// A program a tool row's "Copy the command" may name: the two tools, and Git, which Jarvis
/// does not install (it needs the system's own installer).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum CommandTool {
    /// The agent tool, Claude Code.
    Claude,
    /// The GitHub CLI.
    Gh,
    /// Git.
    Git,
}

/// One command a machine's tool row offers to copy (P5-C8): the engine's, for that machine's
/// own system. A tool with no command for the system has none.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ToolCommand {
    /// The program.
    pub tool: CommandTool,
    /// Install or Sign in.
    pub kind: ToolActionKind,
    /// The command, as the user types it in a terminal there.
    pub command: String,
}

/// The commands a machine of system `os` offers to copy (P5-C8): each tool's install
/// ([`copy_command`]), Git's where it has one ([`git_command`]: Linux, the Mac), and each
/// tool's sign-in (the same on every system, D7).
#[must_use]
pub fn commands(os: Platform) -> Vec<ToolCommand> {
    let install = |tool: CommandTool, command: String| ToolCommand {
        tool,
        kind: ToolActionKind::Install,
        command,
    };
    let mut commands = vec![
        install(
            CommandTool::Claude,
            copy_command(Tool::Claude, ToolActionKind::Install, os),
        ),
        install(
            CommandTool::Gh,
            copy_command(Tool::Gh, ToolActionKind::Install, os),
        ),
    ];
    if let Some(git) = git_command(os) {
        commands.push(install(CommandTool::Git, git.to_owned()));
    }
    for (tool, program) in [
        (Tool::Claude, CommandTool::Claude),
        (Tool::Gh, CommandTool::Gh),
    ] {
        commands.push(ToolCommand {
            tool: program,
            kind: ToolActionKind::SignIn,
            command: copy_command(tool, ToolActionKind::SignIn, os),
        });
    }
    commands
}

/// What a machine without Git shows to copy (C4): Git is no [`Tool`], so Jarvis has no install
/// for it; it needs the system's own installer (Ubuntu's needs root; the Mac's opens the
/// system's dialog). None on Windows, where the row says to use the system's installer.
#[must_use]
pub fn git_command(os: Platform) -> Option<&'static str> {
    match os {
        Platform::Linux => Some("sudo apt install git"),
        Platform::Mac => Some("xcode-select --install"),
        Platform::Windows => None,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{
        ActionTail, CommandTool, Platform, SignInCode, TAIL_LINES, Tool, ToolAction,
        ToolActionKind, ToolActionState, after_prompt, commands, copy_command, git_command,
        may_act, one_time_code, redact, sign_in_address, waits_for_code,
    };
    use crate::domain::Timestamp;
    use crate::domain::host::{HostConfig, HostKind, HostName, HostSettings};

    fn machine(agents: bool) -> HostConfig {
        HostConfig {
            name: HostName::new("Ubuntu").unwrap(),
            kind: HostKind::Wsl {
                distro: "Ubuntu".to_owned(),
            },
            settings: HostSettings {
                agents,
                ..HostSettings::default()
            },
        }
    }

    fn action(tool: Tool, kind: ToolActionKind, state: ToolActionState) -> ToolAction {
        ToolAction {
            tool,
            kind,
            state,
            tail: Vec::new(),
            code: None,
            url: None,
            started_at: Timestamp::new("2026-11-28T10:00:00.000Z").unwrap(),
        }
    }

    /// Review Focus 1: nothing is installed on a machine that is not ticked.
    #[test]
    fn install_on_an_unticked_machine_is_invalid() {
        let refused = may_act(&machine(false), Tool::Claude, ToolActionKind::Install, &[]);
        assert_eq!(
            refused,
            Err("agents may not run on Ubuntu: Jarvis installs nothing there".to_owned())
        );
        assert_eq!(
            may_act(&machine(true), Tool::Claude, ToolActionKind::Install, &[]),
            Ok(())
        );
    }

    /// D6, Review Focus 3: one action per tool and machine; a second press while one runs is
    /// refused, another tool or an ended action is not.
    #[test]
    fn a_second_install_while_one_runs_is_invalid() {
        let host = machine(true);
        let running = [action(
            Tool::Gh,
            ToolActionKind::Install,
            ToolActionState::Running,
        )];
        assert_eq!(
            may_act(&host, Tool::Gh, ToolActionKind::Install, &running),
            Err("the GitHub CLI on Ubuntu: an install runs already".to_owned())
        );
        assert_eq!(
            may_act(&host, Tool::Gh, ToolActionKind::SignIn, &running),
            Err("the GitHub CLI on Ubuntu: an install runs already".to_owned()),
            "a sign-in waits for the tool's install too"
        );
        assert_eq!(
            may_act(&host, Tool::Claude, ToolActionKind::Install, &running),
            Ok(())
        );
        let ended = [action(
            Tool::Gh,
            ToolActionKind::Install,
            ToolActionState::Failed {
                reason: "cancelled".to_owned(),
            },
        )];
        assert_eq!(
            may_act(&host, Tool::Gh, ToolActionKind::Install, &ended),
            Ok(()),
            "Try again"
        );
    }

    /// Global Constraints: no secret in a tail. The whole line goes, also when the token came
    /// in two chunks; the last 20 lines are kept.
    #[test]
    fn a_tail_drops_a_line_with_a_token() {
        assert_eq!(redact("Downloading gh"), Some("Downloading gh".to_owned()));
        for secret in [
            "token: gho_0123456789abcdefghijABCD",
            "ghp_0123456789abcdefghijABCD",
            "GITHUB_TOKEN=github_pat_11AAAA",
            "ANTHROPIC_API_KEY=sk-ant-api03-xyz",
        ] {
            assert_eq!(redact(secret), None, "{secret}");
        }
        assert_eq!(redact("gho_short"), Some("gho_short".to_owned()));

        let mut tail = ActionTail::default();
        tail.push(b"step one\nyour token is gho_0123456789");
        tail.push(b"abcdefghijABCD\r\nprogress 10%\rprogress 100%\n\nlast");
        tail.finish();
        assert_eq!(
            tail.lines(),
            vec!["step one", "progress 10%", "progress 100%", "last"]
        );

        let mut long = ActionTail::default();
        for n in 0..30 {
            long.push(format!("line {n}\n").as_bytes());
        }
        assert_eq!(long.lines().len(), TAIL_LINES);
        assert_eq!(long.lines()[0], "line 10");
    }

    /// C4: a clean Ubuntu has no Git and Jarvis has no install for it (no root); the row shows
    /// the system's command. The two tools have their own commands to copy.
    #[test]
    fn git_has_no_install_and_shows_its_command() {
        assert_eq!(git_command(Platform::Linux), Some("sudo apt install git"));
        assert_eq!(git_command(Platform::Mac), Some("xcode-select --install"));
        // Final review Minor 8: Windows gives none (its row says to use the system's installer).
        assert_eq!(git_command(Platform::Windows), None);
        assert_eq!(Platform::from_os("macos"), Some(Platform::Mac));
        assert_eq!(Platform::from_os("linux"), Some(Platform::Linux));
        assert_eq!(Platform::from_os("freebsd"), None);
        assert_eq!(
            copy_command(Tool::Claude, ToolActionKind::Install, Platform::Linux),
            "curl -fsSL https://claude.ai/install.sh | bash"
        );
        let wire = serde_json::to_value(commands(Platform::Linux)).unwrap();
        assert_eq!(
            wire,
            json!([
                {"tool": "claude", "kind": "install",
                 "command": "curl -fsSL https://claude.ai/install.sh | bash"},
                {"tool": "gh", "kind": "install", "command": "sudo apt install gh"},
                {"tool": "git", "kind": "install", "command": "sudo apt install git"},
                {"tool": "claude", "kind": "signIn", "command": "claude auth login --claudeai"},
                {"tool": "gh", "kind": "signIn", "command": "gh auth login --hostname \
                  github.com --web --git-protocol https --skip-ssh-key --scopes project"},
            ])
        );
        assert!(
            commands(Platform::Windows)
                .iter()
                .all(|command| command.tool != super::CommandTool::Git),
            "no Git command where none applies"
        );
        assert_eq!(
            copy_command(Tool::Gh, ToolActionKind::SignIn, Platform::Mac),
            "gh auth login --hostname github.com --web --git-protocol https --skip-ssh-key \
             --scopes project"
        );
    }

    fn ssh_machine() -> HostConfig {
        HostConfig {
            name: HostName::new("box").unwrap(),
            kind: HostKind::Ssh {
                alias: "box".to_owned(),
            },
            settings: HostSettings::default(),
        }
    }

    /// Review Focus 1: nothing is signed in on a machine that is not ticked.
    #[test]
    fn sign_in_on_an_unticked_machine_is_invalid() {
        assert_eq!(
            may_act(&machine(false), Tool::Gh, ToolActionKind::SignIn, &[]),
            Err("agents may not run on Ubuntu: Jarvis signs nothing in there".to_owned())
        );
        assert_eq!(
            may_act(&machine(true), Tool::Gh, ToolActionKind::SignIn, &[]),
            Ok(())
        );
    }

    /// D6, Review Focus 3: a second Sign in while one runs, also while it waits for the code,
    /// is refused; one that ended may be tried again.
    #[test]
    fn a_second_sign_in_while_one_runs_is_invalid() {
        let host = machine(true);
        for state in [ToolActionState::Running, ToolActionState::WaitsForCode] {
            let running = [action(Tool::Claude, ToolActionKind::SignIn, state)];
            assert_eq!(
                may_act(&host, Tool::Claude, ToolActionKind::SignIn, &running),
                Err("Claude Code on Ubuntu: a sign-in runs already".to_owned())
            );
            assert_eq!(
                may_act(&host, Tool::Claude, ToolActionKind::Install, &running),
                Err("Claude Code on Ubuntu: a sign-in runs already".to_owned())
            );
        }
        let ended = [action(
            Tool::Claude,
            ToolActionKind::SignIn,
            ToolActionState::Failed {
                reason: "timed out after 10 minutes".to_owned(),
            },
        )];
        assert_eq!(
            may_act(&host, Tool::Claude, ToolActionKind::SignIn, &ended),
            Ok(()),
            "Try again"
        );
    }

    /// C1: Claude's sign-in reads the pasted code on stdin and uses no `localhost` callback, so
    /// it finishes on an ssh machine too: Sign in is offered there as anywhere. Each machine
    /// also offers both sign-in commands to copy (P5-C8), for its own system.
    #[test]
    fn an_ssh_machine_signs_in_and_offers_the_command_too() {
        let ssh = ssh_machine();
        for tool in [Tool::Claude, Tool::Gh] {
            assert_eq!(may_act(&ssh, tool, ToolActionKind::SignIn, &[]), Ok(()));
        }
        for os in [Platform::Linux, Platform::Mac, Platform::Windows] {
            let sign_ins: Vec<(CommandTool, String)> = commands(os)
                .into_iter()
                .filter(|command| command.kind == ToolActionKind::SignIn)
                .map(|command| (command.tool, command.command))
                .collect();
            assert_eq!(
                sign_ins,
                [
                    (
                        CommandTool::Claude,
                        "claude auth login --claudeai".to_owned()
                    ),
                    (
                        CommandTool::Gh,
                        "gh auth login --hostname github.com --web --git-protocol https \
                         --skip-ssh-key --scopes project"
                            .to_owned()
                    ),
                ],
                "{os:?}"
            );
        }
    }

    /// C1, C2: once its output named the address, Claude's sign-in waits for the code from the
    /// page; GitHub's runs on while the user types its one-time code in the browser.
    #[test]
    fn a_claude_sign_in_waits_for_the_code_and_a_gh_one_does_not() {
        assert_eq!(
            after_prompt(Tool::Claude, true),
            ToolActionState::WaitsForCode
        );
        assert_eq!(after_prompt(Tool::Claude, false), ToolActionState::Running);
        assert_eq!(after_prompt(Tool::Gh, true), ToolActionState::Running);
        let waits = [action(
            Tool::Claude,
            ToolActionKind::SignIn,
            ToolActionState::WaitsForCode,
        )];
        assert!(waits_for_code(&waits, Tool::Claude));
        assert!(!waits_for_code(&waits, Tool::Gh));
        let runs = [action(
            Tool::Claude,
            ToolActionKind::SignIn,
            ToolActionState::Running,
        )];
        assert!(!waits_for_code(&runs, Tool::Claude));
    }

    /// C1: the code is the page's one line `<code>#<state>`, taken whole and trimmed; an empty
    /// one, a second line or a control character is refused, and the refusal never holds it.
    #[test]
    fn a_pasted_code_is_one_line_of_text() {
        let code = SignInCode("  abc123#state-xyz \n".to_owned());
        assert_eq!(code.checked(), Ok("abc123#state-xyz".to_owned()));
        for bad in ["", "   ", "abc\ndef", "abc\u{1b}[2J", &"x".repeat(5000)] {
            assert!(SignInCode(bad.to_owned()).checked().is_err(), "{bad:?}");
        }
        let refused = SignInCode("secret-code\n#second".to_owned())
            .checked()
            .unwrap_err();
        assert!(!refused.contains("secret"), "{refused}");
    }

    /// P5-R13, review I1: the only addresses a sign-in may name are gh's device page exactly
    /// and Claude's authorize page with any query; gh's code is `XXXX-XXXX` of capitals and
    /// digits. Both are the engine's rules, not only the helper's.
    #[test]
    fn only_the_exact_sign_in_addresses_and_the_code_shape_pass() {
        assert!(sign_in_address(Tool::Gh, "https://github.com/login/device"));
        let claude = "https://claude.ai/oauth/authorize?code=true&state=Zx_9-a";
        assert!(sign_in_address(Tool::Claude, claude));
        for (tool, url) in [
            (Tool::Gh, "https://evil.example/"),
            (Tool::Gh, "https://github.com/login/device/x"),
            (Tool::Gh, "https://github.com/someone/page"),
            (Tool::Gh, claude),
            (Tool::Claude, "https://github.com/login/device"),
            (
                Tool::Claude,
                "https://claude.ai.example.com/oauth/authorize?x=1",
            ),
            (Tool::Claude, "http://claude.ai/oauth/authorize?x=1"),
            (Tool::Claude, "https://claude.ai/oauth/authorize/../x?x=1"),
            (Tool::Claude, "https://claude.ai:8443/oauth/authorize?x=1"),
            (Tool::Claude, "https://user@claude.ai/oauth/authorize?x=1"),
            (Tool::Claude, "https://claude.ai/oauth/authorize?x=1#f"),
            (Tool::Claude, "https://evil.example/"),
        ] {
            assert!(!sign_in_address(tool, url), "{tool:?} {url}");
        }
        assert!(one_time_code("1A2B-3C4D"));
        for bad in ["1a2b-3c4d", "1A2B3C4D", "1A2B-3C4D5", "", &"A".repeat(5000)] {
            assert!(!one_time_code(bad), "{bad}");
        }
    }

    /// Fix round 1 (M2): a pasted code is its text on the wire and never in a `{:?}`.
    #[test]
    fn a_sign_in_code_is_text_on_the_wire_and_hidden_in_debug() {
        let code: SignInCode = serde_json::from_value(json!("ABCD-1234")).unwrap();
        assert_eq!(serde_json::to_value(&code).unwrap(), json!("ABCD-1234"));
        assert!(!format!("{code:?}").contains("ABCD"), "{code:?}");
    }

    #[test]
    fn a_tool_action_is_camel_case_on_the_wire() {
        let action = ToolAction {
            tool: Tool::Gh,
            kind: ToolActionKind::SignIn,
            state: ToolActionState::WaitsForCode,
            tail: Vec::new(),
            code: Some("ABCD-1234".to_owned()),
            url: Some("https://github.com/login/device".to_owned()),
            started_at: Timestamp::new("2026-11-27T10:00:00.000Z").unwrap(),
        };
        let wire = json!({"tool": "gh", "kind": "signIn", "state": {"kind": "waitsForCode"},
            "tail": [], "code": "ABCD-1234", "url": "https://github.com/login/device",
            "startedAt": "2026-11-27T10:00:00.000Z"});
        assert_eq!(serde_json::to_value(&action).unwrap(), wire);
        assert_eq!(serde_json::from_value::<ToolAction>(wire).unwrap(), action);
        assert_eq!(
            serde_json::to_value(ToolActionState::Failed {
                reason: "timed out after 10 minutes".to_owned()
            })
            .unwrap(),
            json!({"kind": "failed", "reason": "timed out after 10 minutes"})
        );
    }
}
