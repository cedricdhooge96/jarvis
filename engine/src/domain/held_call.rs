//! The held call (user-flow spec §5.5 PERMISSION; facts F1, F8, F10; Decisions D6, D12): the
//! tool call a Worker waits on, what its permission card shows, what an Allow passes to clear
//! it, and the "Always allow" entry the user may add for it.
//!
//! - **Where it is** ([`held`]): the transcript's pending call when present
//!   ([`from_transcript`]), else the job state's `needs` text ([`from_needs`], F8: the call is
//!   often not in the transcript, `<config>/jobs/<id>/state.json` always names it). A pending
//!   `AskUserQuestion`, or neither, is an input wait. `fixtures/port-cases/held-call.json`
//!   holds the cases.
//! - **What the card shows** (Ruling R11): [`HeldCall::tool`] names the kind, and
//!   [`HeldCall::command`] is the Bash command or the bare target: the absolute path, the URL,
//!   empty for a web search. An approval is matched to its call by the same two.
//! - **What an Allow passes** ([`rule_for`]): `Bash(<command>)` with a
//!   backslash kept literally (F1); a compound command gives one `Bash(<part>)` per atomic
//!   part, split at `|`, `;`, `&&` and `||` outside quotes, in order, once each, as the agent
//!   tool checks each part (F10, F16, Ruling R53), but only for a command that fits one
//!   allowlist grammar (`fits_the_grammar`, Ruling R57: plain words, quotes, the four
//!   operators, `>`/`>>` to a plain path, `2>&1`): any other command (a comment, an
//!   expansion, a substitution, arithmetic, a group, a heredoc, a line break, R54, R55) has
//!   no rule; a redirect `>` or
//!   `>>` to a file adds `Edit(<target>)` (F1: the write is the held part). Edit and Write take
//!   `Edit(<path in the worktree>)`, or `Edit(//<abs>)` outside it (F1: a Write rule clears
//!   nothing); Read `Read(//<abs>)`; a web search `WebSearch`; a fetch
//!   `WebFetch(domain:<host>)`; an MCP tool its name (`mcp__<server>__<tool>`, a name with no
//!   tool part has none). A part that starts with a reserved word, `read`, `mapfile`,
//!   `readarray` or a shell builtin has no rule. A rule never holds `*` (a wildcard grants
//!   more than the user saw): a command with a glob has none, nor has any other call, and its
//!   Allow resumes the agent in Safe auto until its next step ([`Grant::SafeAuto`], D12).
//! - **Always** (D6): the field starts with the Bash command ([`always_for`]; none for the
//!   kinds with no rule, a line break, a compound command or a redirect that writes a file,
//!   whose entry would not clear the call, or any other call), and the user may cut words from its
//!   end ([`always_entry`]: the command or its first words, never wider; a cut that holds a
//!   command runner or interpreter word, `bash`, `env`, `node`, is refused: [`AllowError::Runner`],
//!   Ruling R7; the whole command is an exact entry whatever it holds).
//!
//! Pure: the Run reads the transcript and the job state; these rules read the text.

use std::path::Path;

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use super::agents::{AgentRow, Turn, UserWait, WaitingFor, turn, user_wait};
use super::allow_list::{AllowError, valid_entry};
use super::repo_setup::{AllowEntry, AllowMatch, AllowSource};
use super::transcript::{PendingCall, TranscriptTail};

/// The most characters of another call's compact JSON input its card shows.
const SUMMARY_CHARS: usize = 200;

/// How a job state's `needs` names a held call: `approve <Label>: <target>` (F8).
const NEEDS_LEAD: &str = "approve ";

/// The signs no path in an `Edit(…)` or `Read(…)` rule may hold: a pattern's (gitignore's:
/// `*`, `?`, `[`; Ruling R55), so the rule would match more files than the call names, and
/// `(` and `)`, at which claude splits an `--allowedTools` value (Ruling R59).
const PATTERN_SIGNS: [char; 5] = ['*', '?', '[', '(', ')'];

/// The signs that end a redirect's target word.
const WORD_ENDS: [char; 7] = [';', '|', '&', '<', '>', '(', ')'];

/// A tool call a Worker waits on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum HeldCall {
    /// A shell command.
    Bash {
        /// The command, as the agent wrote it.
        command: String,
    },
    /// An edit of a file (`Edit`, `MultiEdit`; `needs`' `Update` and `Edit`).
    Edit {
        /// The file's path, as the call names it.
        path: String,
    },
    /// A file written whole.
    Write {
        /// The file's path.
        path: String,
    },
    /// A read of a file.
    Read {
        /// The file's path.
        path: String,
    },
    /// A web search.
    WebSearch,
    /// A fetch of a URL.
    WebFetch {
        /// The URL.
        url: String,
    },
    /// An MCP tool's call.
    Mcp {
        /// The tool's name, `mcp__<server>__<tool>`.
        tool: String,
    },
    /// A call the row waits on ("permission prompt") that Jarvis cannot read: neither the
    /// transcript nor the job state names it (Ruling R32). No rule clears it; its Allow is
    /// Safe auto until the next step (D12).
    Unread,
    /// Any other call: no rule names it narrowly.
    Other {
        /// The tool's name, or the label `needs` gives.
        tool: String,
        /// What the call holds, in one line: its input as compact JSON (its first 200
        /// characters), or the text after `needs`' label.
        summary: String,
    },
}

impl HeldCall {
    /// The kind the card names (Ruling R11): the tool's name, `Edit` for every edit.
    #[must_use]
    pub fn tool(&self) -> &str {
        match self {
            Self::Bash { .. } => "Bash",
            Self::Edit { .. } => "Edit",
            Self::Write { .. } => "Write",
            Self::Read { .. } => "Read",
            Self::WebSearch => "WebSearch",
            Self::WebFetch { .. } => "WebFetch",
            Self::Mcp { tool } | Self::Other { tool, .. } => tool,
            Self::Unread => "",
        }
    }

    /// What the card shows of the call (Ruling R11): the Bash command, the path, the URL, the
    /// summary of another call; empty for a web search and an MCP tool.
    #[must_use]
    pub fn command(&self) -> &str {
        match self {
            Self::Bash { command } => command,
            Self::Edit { path } | Self::Write { path } | Self::Read { path } => path,
            Self::WebFetch { url } => url,
            Self::Other { summary, .. } => summary,
            Self::WebSearch | Self::Mcp { .. } | Self::Unread => "",
        }
    }
}

/// What an Allow passes to the resumed copy (F1, D12).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Grant {
    /// The allow rules, `--allowedTools <r1> <r2> --` ([`rule_for`]).
    Rules(Vec<String>),
    /// No rule clears the call: the copy runs in Safe auto (`--permission-mode auto`) until
    /// its next step, whose resume passes the repository's mode again (D12).
    SafeAuto,
}

/// The call the transcript's pending `call` makes: `Bash` with a command that is not blank,
/// `Edit` and `MultiEdit`, `Write` and `Read` with a `file_path`, `WebSearch`, `WebFetch` with
/// a `url`, an `mcp__` tool; any other (or one without its field) is [`HeldCall::Other`].
#[must_use]
pub fn from_transcript(call: &PendingCall) -> HeldCall {
    let field = |name: &str| {
        call.input
            .get(name)
            .and_then(Value::as_str)
            .filter(|text| !text.trim().is_empty())
            .map(str::to_owned)
    };
    let held = match call.tool.as_str() {
        "Bash" => field("command").map(|command| HeldCall::Bash { command }),
        "Edit" | "MultiEdit" => field("file_path").map(|path| HeldCall::Edit { path }),
        "Write" => field("file_path").map(|path| HeldCall::Write { path }),
        "Read" => field("file_path").map(|path| HeldCall::Read { path }),
        "WebSearch" => Some(HeldCall::WebSearch),
        "WebFetch" => field("url").map(|url| HeldCall::WebFetch { url }),
        tool if tool.starts_with("mcp__") => Some(HeldCall::Mcp {
            tool: tool.to_owned(),
        }),
        _ => None,
    };
    held.unwrap_or_else(|| HeldCall::Other {
        tool: call.tool.clone(),
        summary: call.input.to_string().chars().take(SUMMARY_CHARS).collect(),
    })
}

/// The call a job state's `needs` names (F8): `approve <Label>: <target>` or `approve Web
/// Search`. The labels `Bash`, `Update` and `Edit` (an edit), `Write`, `Read`, `Web Search`
/// and `Fetch` give their calls; any other label (or a known one with no target) is
/// [`HeldCall::Other`]. None for a text that is no approval: no held call.
#[must_use]
pub fn from_needs(needs: &str) -> Option<HeldCall> {
    let asked = needs.trim().strip_prefix(NEEDS_LEAD)?;
    let (label, target) = asked
        .split_once(": ")
        .map_or((asked.trim(), ""), |(label, target)| {
            (label.trim(), target.trim())
        });
    if label.is_empty() {
        return None;
    }
    let target_of = || (!target.is_empty()).then(|| target.to_owned());
    let held = match label {
        "Bash" => target_of().map(|command| HeldCall::Bash { command }),
        "Update" | "Edit" => target_of().map(|path| HeldCall::Edit { path }),
        "Write" => target_of().map(|path| HeldCall::Write { path }),
        "Read" => target_of().map(|path| HeldCall::Read { path }),
        "Web Search" => Some(HeldCall::WebSearch),
        "Fetch" => target_of().map(|url| HeldCall::WebFetch { url }),
        _ => None,
    };
    Some(held.unwrap_or_else(|| HeldCall::Other {
        tool: label.to_owned(),
        summary: target.to_owned(),
    }))
}

/// The call a waiting Worker holds: the transcript's pending call wins (none for
/// `AskUserQuestion`, a question to the user), else the job state's `needs` (F8), else, for
/// a row that waits on "permission prompt", [`HeldCall::Unread`] (Ruling R32, Review Focus 1:
/// never an input wait). None: an input wait.
#[must_use]
pub(crate) fn held(
    row: Option<&AgentRow>,
    tail: &TranscriptTail,
    needs: Option<&str>,
) -> Option<HeldCall> {
    match &tail.pending {
        Some(call) => {
            (user_wait(Some(&call.tool)) == UserWait::Permission).then(|| from_transcript(call))
        }
        None => needs.and_then(from_needs).or_else(|| {
            matches!(
                turn(row),
                Turn::WaitsOnUser(Some(WaitingFor::PermissionPrompt))
            )
            .then_some(HeldCall::Unread)
        }),
    }
}

/// The allow rules that clear exactly `call` for a copy that runs in `worktree` (F1, F10; see
/// the module head). None for a call no rule names that narrowly: a command or a path holding
/// `*`, a URL with no host, any other call.
#[must_use]
pub fn rule_for(call: &HeldCall, worktree: &Path) -> Option<Vec<String>> {
    let root = worktree.to_string_lossy();
    let root = root.trim_end_matches('/');
    match call {
        HeldCall::Bash { command } => bash_rules(command, root),
        HeldCall::Edit { path } | HeldCall::Write { path } => {
            edit_rule(path, root).map(|rule| vec![rule])
        }
        HeldCall::Read { path } => read_rule(path, root).map(|rule| vec![rule]),
        HeldCall::WebSearch => Some(vec!["WebSearch".to_owned()]),
        HeldCall::WebFetch { url } => {
            let url = url::Url::parse(url).ok()?;
            url.host_str()
                .filter(|host| plain_host(host))
                .map(|host| vec![format!("WebFetch(domain:{host})")])
        }
        HeldCall::Mcp { tool } => plain_mcp_tool(tool).then(|| vec![tool.clone()]),
        HeldCall::Other { .. } | HeldCall::Unread => None,
    }
}

/// The text the "Always allow in this repository" field starts with (D6): the Bash command,
/// trimmed, when it may be an entry ([`valid_entry`]: one line, no `*`, Ruling R13) and an
/// entry of it would clear it (Rulings R28, R31, R53): none for a compound command (`|`, `;`,
/// `&&`, `||`: the agent tool checks each part, F10, F16), a command outside the grammar
/// (`fits_the_grammar`, R57), and a
/// redirect that writes a file (`>`, `>>` to a path, F1: the write is held apart), while
/// `2>&1` and a redirect to `/dev/…` write no file; none for every other call (entries are
/// commands).
#[must_use]
pub fn always_for(call: &HeldCall) -> Option<String> {
    let HeldCall::Bash { command } = call else {
        return None;
    };
    let chars: Vec<char> = command.chars().collect();
    let bare = unquoted(&chars);
    let writes = redirect_words(&chars, &bare)
        .iter()
        .any(|word| !word.is_empty() && !word.starts_with("/dev/"));
    if writes || named_parts(&chars, &bare)?.len() > 1 {
        return None;
    }
    let command = command.trim();
    valid_entry(command, AllowMatch::Exact)
        .ok()
        .map(|()| command.to_owned())
}

/// The allow list entry of an Always (D6, Review Focus 2): `typed` (trimmed) must be `held`
/// (the Question's `always`), an exact entry, or `held` cut at a word boundary, at least one
/// word, a prefix entry; granted, set here. Both must be entries ([`valid_entry`]), so a cut
/// that ends on an operator, and any cut of a command with a glob, is refused.
///
/// # Errors
///
/// Why `typed` is no entry: [`valid_entry`]'s reasons, or [`AllowError::NotAWordPrefix`].
pub fn always_entry(held: &str, typed: &str) -> Result<AllowEntry, AllowError> {
    let (held, typed) = (held.trim(), typed.trim());
    valid_entry(held, AllowMatch::Exact)?;
    valid_entry(typed, AllowMatch::Exact)?;
    let match_ = if typed == held {
        AllowMatch::Exact
    } else if held
        .strip_prefix(typed)
        .is_some_and(|rest| rest.starts_with(char::is_whitespace))
    {
        AllowMatch::Prefix
    } else {
        return Err(AllowError::NotAWordPrefix);
    };
    // R7: the held command is exact, always allowed; a cut that holds a runner word is not.
    valid_entry(typed, match_)?;
    // R59, R62: an entry whose command word is missing (`X=1`), not a plain word or a builtin
    // that changes the shell would grant every command after it (`Bash(X=1:*)`).
    let first = typed.split_whitespace().next().unwrap_or_default();
    if !plain_command(typed) || (match_ == AllowMatch::Prefix && assignment(first)) {
        return Err(AllowError::ChangesTheShell);
    }
    Ok(AllowEntry::new(
        typed.to_owned(),
        match_,
        true,
        AllowSource::SetHere,
    ))
}

/// Why a remote device's Always is refused (spec §10 rule 7, D6): only the desktop widens a
/// repository's allow list. The gate refuses it (`protocol::gate`), and an approval that names
/// a device and an Always is taken with it, nothing added and nothing relayed.
pub const ALWAYS_AT_THE_DESKTOP: &str =
    "Always allow adds to the repository's allow list; add it at the desktop";

/// How the note of an approval whose Always is refused begins: nothing is added and nothing
/// relayed, and its Question stays open to the next answer.
const NOT_ADDED: &str = "not added to the allow list: ";

/// The note of an approval whose Always is refused, with `why`.
#[must_use]
pub(crate) fn not_added(why: &str) -> String {
    format!("{NOT_ADDED}{why}")
}

/// Whether `note` is an approval's refused Always ([`not_added`]): it decided nothing.
#[must_use]
pub(crate) fn refused_always(note: Option<&str>) -> bool {
    note.is_some_and(|note| note.starts_with(NOT_ADDED))
}

/// Reads a stored grant: a [`Grant`], or the one rule a store before user-flow P2 Task 6
/// wrote as a string (`rule: "Bash(npm test)"`).
///
/// # Errors
///
/// As serde: a value that is neither.
pub(crate) fn stored_grant<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<Grant>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Stored {
        Grant(Grant),
        Rule(String),
    }
    Ok(
        Option::<Stored>::deserialize(deserializer)?.map(|stored| match stored {
            Stored::Grant(grant) => grant,
            Stored::Rule(rule) => Grant::Rules(vec![rule]),
        }),
    )
}

/// The rules of a Bash `command` (see [`rule_for`]).
fn bash_rules(command: &str, root: &str) -> Option<Vec<String>> {
    if command.contains('*') {
        return None;
    }
    let chars: Vec<char> = command.chars().collect();
    let bare = unquoted(&chars);
    let mut rules: Vec<String> = Vec::new();
    for rule in named_parts(&chars, &bare)?
        .iter()
        .map(|part| format!("Bash({part})"))
    {
        if !rules.contains(&rule) {
            rules.push(rule);
        }
    }
    for target in redirect_targets(&chars, &bare) {
        if let Some(rule) = edit_rule(&target, root).filter(|rule| !rules.contains(rule)) {
            rules.push(rule);
        }
    }
    Some(rules)
}

/// The builtins whose part changes what a later part runs or how (Rulings R59, R62): no rule
/// names such a part, and no Always starts with one. `cd` stays (F10).
const SHELL_BUILTINS: [&str; 23] = [
    "alias", "hash", "export", "source", ".", "eval", "exec", "set", "unset", "builtin", "command",
    "enable", "trap", "declare", "typeset", "readonly", "local", "printf", "pushd", "popd",
    "shopt", "ulimit", "umask",
];

/// The shell's reserved words, and `read`, `mapfile` and `readarray` (P3 Task 10, the R62
/// re-review's minors): a part that starts with one changes what the next part runs or how
/// (`time export PATH=./bin; git status`, `read PATH; git status`), so no rule names it, as it
/// names no builtin of [`SHELL_BUILTINS`]. The punctuation words cannot pass
/// [`plain_command`]'s word check anyway; they are listed to say so.
const RESERVED_WORDS: [&str; 24] = [
    "!",
    "time",
    "if",
    "then",
    "else",
    "elif",
    "fi",
    "for",
    "while",
    "until",
    "do",
    "done",
    "case",
    "esac",
    "select",
    "function",
    "{",
    "}",
    "[[",
    "]]",
    "coproc",
    "read",
    "mapfile",
    "readarray",
];

/// Whether `word` is a plain assignment, `NAME=value` with a value of plain word characters
/// (no quote: a quoted value would hide where the next word starts).
fn assignment(word: &str) -> bool {
    word.split_once('=').is_some_and(|(name, value)| {
        name.chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
            && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
            && value.chars().all(word_char)
    })
}

/// Whether a part (or an Always entry) runs one plain command (Ruling R62): after its plain
/// assignments (`X=1 npm test`), a first word of `[A-Za-z0-9_./-]` only (no quote, so it is
/// the word the shell looks up) that is not one of [`SHELL_BUILTINS`]. A part that only
/// assigns (`PATH=./bin`, `PATH+=:./bin`) has none.
fn plain_command(part: &str) -> bool {
    part.split_whitespace()
        .find(|word| !assignment(word))
        .is_some_and(|first| {
            first
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "_./-".contains(c))
                && !SHELL_BUILTINS.contains(&first)
                && !RESERVED_WORDS.contains(&first)
        })
}

/// Whether a `WebFetch` host may go in a rule (Ruling R62): `[a-z0-9]`, then `[a-z0-9.-]`,
/// ending on `[a-z0-9]`, no `..`; or a bracketed IPv6 address. A `*` (every host), `(`, `)`
/// or `,` (claude splits an `--allowedTools` value at them) never does.
fn plain_host(host: &str) -> bool {
    if let Some(inside) = host
        .strip_prefix('[')
        .and_then(|rest| rest.strip_suffix(']'))
    {
        return !inside.is_empty()
            && inside.chars().all(|c| c.is_ascii_hexdigit() || c == ':')
            && !inside.chars().any(|c| c.is_ascii_uppercase());
    }
    let edge = |c: Option<char>| c.is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit());
    edge(host.chars().next())
        && edge(host.chars().last())
        && host
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '.' || c == '-')
        && !host.contains("..")
}

/// Whether an MCP tool's name may be a rule (Ruling R62): `mcp__<server>__<tool>`, both parts
/// not empty, `[A-Za-z0-9_-]` only.
fn plain_mcp_tool(tool: &str) -> bool {
    tool.strip_prefix("mcp__").is_some_and(|rest| {
        // `mcp__<server>__<tool>`: with no tool part the rule would name a whole server.
        rest.split_once("__")
            .is_some_and(|(server, tool)| !server.is_empty() && !tool.is_empty())
            && rest
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    })
}

/// The atomic parts of a command, trimmed, whose rules the engine may name; none when it may
/// name none (the safe-auto fallback, D12): the command does not fit the grammar
/// ([`fits_the_grammar`], R57); it holds `(` or `)` anywhere, quoted too (Ruling R59: claude
/// 2.1.328 splits an `--allowedTools` value at them, so a quoted `)` would add rules the
/// call never names); a part is blank (`;;`, `| |`, an operator first or last: bash refuses
/// it); or a part runs no plain command ([`plain_command`]: it only assigns, its first word is
/// quoted or is a builtin that changes the shell).
fn named_parts(chars: &[char], bare: &[bool]) -> Option<Vec<String>> {
    if chars.contains(&'(') || chars.contains(&')') || !fits_the_grammar(chars) {
        return None;
    }
    let parts: Vec<String> = atomic_parts(chars, bare)
        .iter()
        .map(|part| part.trim().to_owned())
        .collect();
    let named = parts.iter().all(|part| plain_command(part));
    named.then_some(parts)
}

/// For each character of `chars`, whether it stands outside quotes and is no quote, escape or
/// escaped character: where a shell reads an operator.
fn unquoted(chars: &[char]) -> Vec<bool> {
    let (mut single, mut double, mut escaped) = (false, false, false);
    chars
        .iter()
        .map(|&c| {
            if escaped {
                escaped = false;
                return false;
            }
            match c {
                '\\' if !single => {
                    escaped = true;
                    false
                }
                '\'' if !double => {
                    single = !single;
                    false
                }
                '"' if !single => {
                    double = !double;
                    false
                }
                _ => !single && !double,
            }
        })
        .collect()
}

/// Whether a character is a plain word's (Ruling R57): `[A-Za-z0-9_./=:,@+%-]`.
fn word_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || "_./=:,@+%-".contains(c)
}

/// Whether the command fits the one grammar whose atomic parts the engine names exactly
/// (Ruling R57, an allowlist; facts F1, F16). Outside quotes: plain words ([`word_char`]),
/// spaces and tabs, the operators `|`, `;`, `&&`, `||`, and the redirects `> <path>` and
/// `>> <path>` (a fd number before them too; the path plain word characters only) and
/// `2>&1`. Inside single quotes anything but a line break; inside double quotes anything but
/// `$`, a backtick, `\` and a line break. Anything else anywhere (a comment, an expansion, a
/// substitution, a glob, a group, a subshell, arithmetic, a heredoc, `&` alone, a line
/// break, `\`, an unclosed quote) does not fit: no rule, the safe-auto fallback (D12), and no
/// Always. A text the shell reads as data is then never cut into a part a rule would grant.
fn fits_the_grammar(chars: &[char]) -> bool {
    let at = |index: usize| chars.get(index).copied();
    let closing =
        |from: usize, quote: char| (from..chars.len()).find(|&index| at(index) == Some(quote));
    let blank = |c: Option<char>| c.is_some_and(|c| c == ' ' || c == '\t');
    let mut index = 0;
    while let Some(c) = at(index) {
        index = match c {
            c if word_char(c) || c == ' ' || c == '\t' => index + 1,
            '\'' | '"' => {
                let Some(end) = closing(index + 1, c) else {
                    return false;
                };
                let barred: &[char] = if c == '\'' {
                    &['\n', '\r']
                } else {
                    &['\n', '\r', '$', '`', '\\']
                };
                if chars
                    .get(index + 1..end)
                    .unwrap_or_default()
                    .iter()
                    .any(|inside| barred.contains(inside))
                {
                    return false;
                }
                end + 1
            }
            '|' if at(index + 1) == Some('|') => index + 2,
            '&' if at(index + 1) == Some('&') => index + 2,
            '|' | ';' => index + 1,
            // `2>&1`, ending a word.
            '>' if at(index + 1) == Some('&') => {
                let joins = index.checked_sub(1).and_then(at) == Some('2')
                    && at(index + 2) == Some('1')
                    && at(index + 3).is_none_or(|next| !word_char(next));
                if !joins {
                    return false;
                }
                index + 3
            }
            '>' => {
                let mut next = index + 1;
                if at(next) == Some('>') {
                    next += 1;
                }
                while blank(at(next)) {
                    next += 1;
                }
                let start = next;
                while at(next).is_some_and(word_char) {
                    next += 1;
                }
                // R59: the target ends at a blank, an operator or the end; a quote glued to it
                // would name another file.
                let ends = at(next).is_none_or(|c| c == ' ' || c == '\t' || "|;&>".contains(c));
                if next == start || !ends {
                    return false;
                }
                next
            }
            _ => return false,
        };
    }
    true
}

/// The atomic parts of a command (fact F16, Ruling R53): split at each `|`, `;`, `&&` and
/// `||` outside quotes, as the agent tool checks each part. A `|` after `>` (`>|` writes) and
/// an `&` that is not `&&` (`2>&1`, `&>`) split nothing. A blank part stays: [`named_parts`] refuses it.
fn atomic_parts(chars: &[char], bare: &[bool]) -> Vec<String> {
    let at = |index: usize| chars.get(index).copied();
    let mut parts = Vec::new();
    let (mut start, mut index) = (0, 0);
    while let Some(c) = at(index) {
        let before = index.checked_sub(1).and_then(at);
        let operator = if bare.get(index) == Some(&true) {
            match (c, at(index + 1)) {
                ('|', Some('|')) | ('&', Some('&')) => 2,
                ('|', _) if before != Some('>') => 1,
                (';', _) => 1,
                _ => 0,
            }
        } else {
            0
        };
        if operator == 0 {
            index += 1;
            continue;
        }
        parts.push(chars.get(start..index).unwrap_or_default().iter().collect());
        index += operator;
        start = index;
    }
    parts.push(chars.get(start..).unwrap_or_default().iter().collect());
    parts
}

/// The files the command's redirects write ([`redirect_words`]); `/dev/…` is no file. In a
/// command that fits the grammar ([`fits_the_grammar`]) each is a plain path.
fn redirect_targets(chars: &[char], bare: &[bool]) -> Vec<String> {
    redirect_words(chars, bare)
        .into_iter()
        .filter(|word| !word.is_empty() && !word.starts_with("/dev/"))
        .collect()
}

/// The word after each `>` or `>>` outside quotes (an fd number before it, or `&>`, too), its
/// quotes removed: what each redirect writes to. A `>&` joins two streams and names none.
fn redirect_words(chars: &[char], bare: &[bool]) -> Vec<String> {
    let mut targets = Vec::new();
    for (index, &c) in chars.iter().enumerate() {
        let outside = bare.get(index) == Some(&true);
        let after_another = index
            .checked_sub(1)
            .is_some_and(|before| chars.get(before) == Some(&'>'));
        if c != '>' || !outside || after_another {
            continue;
        }
        let mut next = index + 1;
        if chars.get(next) == Some(&'>') {
            next += 1;
        }
        match chars.get(next) {
            Some('&' | '(') => continue,
            Some('|') => next += 1,
            _ => {}
        }
        while chars.get(next).is_some_and(|c| c.is_whitespace()) {
            next += 1;
        }
        targets.push(word_at(chars, next));
    }
    targets
}

/// The shell word that starts at `start`, its quotes and escapes removed.
fn word_at(chars: &[char], start: usize) -> String {
    let mut word = String::new();
    let (mut single, mut double) = (false, false);
    let mut index = start;
    while let Some(&c) = chars.get(index) {
        if single {
            if c == '\'' {
                single = false;
            } else {
                word.push(c);
            }
        } else if double {
            match c {
                '"' => double = false,
                '\\' if matches!(chars.get(index + 1), Some('"' | '\\' | '$' | '`')) => {
                    index += 1;
                    word.extend(chars.get(index));
                }
                _ => word.push(c),
            }
        } else {
            match c {
                '\'' => single = true,
                '"' => double = true,
                '\\' => {
                    index += 1;
                    word.extend(chars.get(index));
                }
                c if c.is_whitespace() || WORD_ENDS.contains(&c) => break,
                c => word.push(c),
            }
        }
        index += 1;
    }
    word
}

/// `path` (absolute, or relative to the worktree `root`) with `.` and `..` folded, absolute;
/// none for a relative path with no `root` to join it to.
fn absolute(path: &str, root: &str) -> Option<String> {
    let joined = if path.starts_with('/') {
        path.to_owned()
    } else if root.is_empty() {
        return None;
    } else {
        format!("{root}/{path}")
    };
    let mut parts: Vec<&str> = Vec::new();
    for part in joined.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            part => parts.push(part),
        }
    }
    Some(format!("/{}", parts.join("/")))
}

/// The rule of an Edit or Write of `path`: `Edit(<path in the worktree>)`, `Edit(//<abs>)`
/// outside it (a relative path with no worktree known stays as it is). None for a blank path
/// or one holding `*`, `?` or `[` (a pattern, R55).
fn edit_rule(path: &str, root: &str) -> Option<String> {
    let path = path.trim();
    if path.is_empty() || path.contains(PATTERN_SIGNS) {
        return None;
    }
    let Some(full) = absolute(path, root) else {
        return Some(format!("Edit({})", path.trim_start_matches("./")));
    };
    let inside = (!root.is_empty())
        .then(|| full.strip_prefix(root)?.strip_prefix('/'))
        .flatten()
        .filter(|inside| !inside.is_empty());
    Some(match inside {
        Some(inside) => format!("Edit({inside})"),
        None => format!("Edit(/{full})"),
    })
}

/// The rule of a Read of `path`: `Read(//<abs>)`. None for a blank path, one holding `*`, `?` or `[`, or a
/// relative one with no worktree known.
fn read_rule(path: &str, root: &str) -> Option<String> {
    let path = path.trim();
    if path.is_empty() || path.contains(PATTERN_SIGNS) {
        return None;
    }
    absolute(path, root).map(|full| format!("Read(/{full})"))
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use serde::Deserialize;
    use serde_json::json;

    use super::{HeldCall, always_entry, always_for, from_needs, from_transcript, held, rule_for};
    use crate::domain::allow_list::AllowError;
    use crate::domain::repo_setup::{AllowMatch, AllowSource};
    use crate::domain::transcript::{PendingCall, TranscriptTail};

    #[derive(Deserialize)]
    struct Cases {
        worktree: String,
        cases: Vec<Case>,
    }

    #[derive(Deserialize)]
    struct Case {
        name: String,
        #[serde(default)]
        needs: Option<String>,
        #[serde(default)]
        call: Option<PendingCall>,
        held: HeldCall,
        tool: String,
        command: String,
        rule: Option<Vec<String>>,
        always: Option<String>,
    }

    fn cases() -> Cases {
        let cases: Cases =
            serde_json::from_str(include_str!("../../../fixtures/port-cases/held-call.json"))
                .unwrap();
        assert!(!cases.cases.is_empty());
        cases
    }

    /// The case's call: from its `needs`, else its transcript call.
    fn held_of(case: &Case) -> HeldCall {
        match (&case.needs, &case.call) {
            (Some(needs), None) => from_needs(needs).unwrap_or_else(|| panic!("{}", case.name)),
            (None, Some(call)) => from_transcript(call),
            _ => panic!("{}: a case has needs or a call", case.name),
        }
    }

    #[test]
    fn needs_labels_give_their_calls() {
        let cases = cases();
        let mut seen = 0;
        for case in cases.cases.iter().filter(|case| case.needs.is_some()) {
            assert_eq!(held_of(case), case.held, "{}", case.name);
            seen += 1;
        }
        assert!(seen >= 8, "every label has a case");
        assert_eq!(from_needs(""), None, "no needs, no held call");
        assert_eq!(from_needs("  "), None);
        assert_eq!(from_needs("answer the question"), None, "not an approval");
    }

    #[test]
    fn transcript_calls_give_their_held_calls_and_each_case_its_card_and_rule() {
        let cases = cases();
        let worktree = Path::new(&cases.worktree);
        for case in &cases.cases {
            let call = held_of(case);
            assert_eq!(call, case.held, "{}", case.name);
            assert_eq!(call.tool(), case.tool, "{} tool", case.name);
            assert_eq!(call.command(), case.command, "{} command", case.name);
            assert_eq!(rule_for(&call, worktree), case.rule, "{} rule", case.name);
            assert_eq!(always_for(&call), case.always, "{} always", case.name);
        }
    }

    fn tail(pending: Option<PendingCall>) -> TranscriptTail {
        TranscriptTail {
            found: true,
            last_text: Some("Next I run the tests.".to_owned()),
            pending,
            ended: false,
            ..TranscriptTail::default()
        }
    }

    #[test]
    fn the_transcript_call_wins_over_needs() {
        let call = PendingCall {
            tool: "Bash".to_owned(),
            input: json!({"command": "npm test"}),
            cwd: None,
        };
        let needs = Some("approve Update: /repos/acme-demo/README.md");
        assert_eq!(
            held(None, &tail(Some(call)), needs),
            Some(HeldCall::Bash {
                command: "npm test".to_owned()
            })
        );
        assert_eq!(
            held(None, &tail(None), needs),
            Some(HeldCall::Edit {
                path: "/repos/acme-demo/README.md".to_owned()
            }),
            "no call in the transcript: needs tells it (F8)"
        );
        assert_eq!(
            held(None, &tail(None), None),
            None,
            "neither: an input wait"
        );
        let ask = PendingCall {
            tool: "AskUserQuestion".to_owned(),
            input: json!({"questions": []}),
            cwd: None,
        };
        assert_eq!(
            held(None, &tail(Some(ask)), needs),
            None,
            "AskUserQuestion is an input wait"
        );
    }

    /// R32, Review Focus 1: a row that waits on "permission prompt" with no call read holds a
    /// call Jarvis cannot read, never an input wait; any other waiting row is an input wait.
    #[test]
    fn a_permission_prompt_with_no_call_read_is_an_unread_call() {
        let row = |word: &str| {
            crate::domain::agents::parse_rows(
                &json!([{"id": "fake-1", "sessionId": "s-1", "name": "gh-1",
                    "kind": "background", "status": "waiting", "state": "blocked",
                    "waitingFor": word}])
                .to_string(),
            )
            .unwrap()
            .rows
            .remove(0)
        };
        let prompt = row("permission prompt");
        assert_eq!(
            held(Some(&prompt), &tail(None), None),
            Some(HeldCall::Unread)
        );
        assert_eq!(
            held(Some(&prompt), &tail(None), Some("answer it")),
            Some(HeldCall::Unread),
            "a needs that is no approval names no call"
        );
        assert_eq!(
            held(Some(&prompt), &tail(None), Some("approve Web Search")),
            Some(HeldCall::WebSearch)
        );
        assert_eq!(held(Some(&row("input needed")), &tail(None), None), None);
        assert_eq!(rule_for(&HeldCall::Unread, Path::new(WORKTREE)), None);
        assert_eq!(always_for(&HeldCall::Unread), None);
    }

    fn bash(command: &str) -> HeldCall {
        HeldCall::Bash {
            command: command.to_owned(),
        }
    }

    const WORKTREE: &str = "/repos/acme-demo/.claude/worktrees/gh-17";

    fn rules(command: &str) -> Option<Vec<String>> {
        rule_for(&bash(command), Path::new(WORKTREE))
    }

    #[expect(
        clippy::unnecessary_wraps,
        reason = "the expected value of `rule_for`, which is an Option"
    )]
    fn owned(rules: &[&str]) -> Option<Vec<String>> {
        Some(rules.iter().map(|rule| (*rule).to_owned()).collect())
    }

    #[test]
    fn bash_rule_keeps_a_backslash() {
        assert_eq!(
            rules(r"touch 'back\slash.txt'"),
            owned(&[r"Bash(touch 'back\slash.txt')"])
        );
        // R57: a backslash outside quotes is outside the grammar: the safe-auto fallback.
        assert_eq!(rules(r"echo a\ b"), None);
    }

    #[test]
    fn a_redirect_adds_an_edit_rule() {
        assert_eq!(
            rules("echo 'a' > nl.txt"),
            owned(&["Bash(echo 'a' > nl.txt)", "Edit(nl.txt)"])
        );
        assert_eq!(
            rules("echo x >>out/log.txt"),
            owned(&["Bash(echo x >>out/log.txt)", "Edit(out/log.txt)"])
        );
        assert_eq!(
            rules(&format!("echo x > {WORKTREE}/a.txt")),
            owned(&[&format!("Bash(echo x > {WORKTREE}/a.txt)"), "Edit(a.txt)"])
        );
        assert_eq!(
            rules("cmd 2> err.txt"),
            owned(&["Bash(cmd 2> err.txt)", "Edit(err.txt)"])
        );
        // A quoted `>` is text; `2>&1` joins streams; /dev/null is no file. R57: a quoted
        // target and `>&2` are outside the grammar.
        assert_eq!(rules("echo '>' x"), owned(&["Bash(echo '>' x)"]));
        assert_eq!(rules("cmd 2> \"err file.txt\""), None);
        assert_eq!(rules("echo x >&2"), None);
        assert_eq!(
            rules("npm test 2>/dev/null"),
            owned(&["Bash(npm test 2>/dev/null)"])
        );
        // R57: a `$` outside quotes is outside the grammar.
        assert_eq!(rules("echo x > $OUT"), None);
    }

    #[test]
    fn a_pipe_gives_a_rule_per_part() {
        assert_eq!(
            rules("npm ls --depth=0 | cat"),
            owned(&["Bash(npm ls --depth=0)", "Bash(cat)"])
        );
        assert_eq!(
            rules("git log --oneline | head -5 > top.txt"),
            owned(&[
                "Bash(git log --oneline)",
                "Bash(head -5 > top.txt)",
                "Edit(top.txt)"
            ])
        );
        // F16, R53: one rule per atomic part, split on `|`, `;`, `&&` and `||` outside quotes.
        assert_eq!(
            rules("npm run lint && npm test"),
            owned(&["Bash(npm run lint)", "Bash(npm test)"])
        );
        // R59: claude splits an `--allowedTools` value at `(` and `)`: none anywhere.
        assert_eq!(rules("node -e \"console.log(7)\" | cat"), None);
        assert_eq!(rules("a || b"), owned(&["Bash(a)", "Bash(b)"]));
        assert_eq!(rules("a; b ;c"), owned(&["Bash(a)", "Bash(b)", "Bash(c)"]));
        assert_eq!(rules("echo 'a | b'"), owned(&["Bash(echo 'a | b')"]));
        assert_eq!(
            rules("echo \"a && b\" x"),
            owned(&["Bash(echo \"a && b\" x)"])
        );
        assert_eq!(
            rules("npm test 2>&1"),
            owned(&["Bash(npm test 2>&1)"]),
            "2>&1 is no &&"
        );
        assert_eq!(
            rules("echo x >| out.txt"),
            None,
            "R57: `>|` is outside the grammar"
        );
        // A command substitution runs a command no part names: the safe-auto fallback.
        assert_eq!(rules("echo \"$(rm -f a)\""), None);
        assert_eq!(rules("echo `id`"), None);
    }

    #[test]
    fn a_glob_write_has_no_rule() {
        assert_eq!(rules("rm -f build/*.tmp"), None);
        assert_eq!(
            rules("grep 'a*' x.txt"),
            None,
            "a quoted * is a wildcard in a rule"
        );
        assert_eq!(always_for(&bash("rm -f build/*.tmp")), None);
        assert_eq!(
            rule_for(
                &HeldCall::Edit {
                    path: format!("{WORKTREE}/src/*.ts")
                },
                Path::new(WORKTREE)
            ),
            None
        );
    }

    #[test]
    fn edit_inside_is_relative_outside_is_absolute() {
        let edit = |path: &str| {
            rule_for(
                &HeldCall::Edit {
                    path: path.to_owned(),
                },
                Path::new(WORKTREE),
            )
        };
        assert_eq!(
            edit(&format!("{WORKTREE}/README.md")),
            owned(&["Edit(README.md)"])
        );
        assert_eq!(
            edit(&format!("{WORKTREE}/a/b.rs")),
            owned(&["Edit(a/b.rs)"])
        );
        assert_eq!(
            edit("/repos/acme-demo/README.md"),
            owned(&["Edit(//repos/acme-demo/README.md)"])
        );
        assert_eq!(
            edit("/repos/acme-demo/.claude/worktrees/gh-170/x"),
            owned(&["Edit(//repos/acme-demo/.claude/worktrees/gh-170/x)"]),
            "a sibling worktree is outside"
        );
        assert_eq!(
            edit("src/a.ts"),
            owned(&["Edit(src/a.ts)"]),
            "a relative path stays"
        );
        let write = rule_for(
            &HeldCall::Write {
                path: format!("{WORKTREE}/new.txt"),
            },
            Path::new(WORKTREE),
        );
        assert_eq!(
            write,
            owned(&["Edit(new.txt)"]),
            "a Write takes an Edit rule (F1)"
        );
    }

    #[test]
    fn always_starts_with_the_whole_command() {
        assert_eq!(
            always_for(&bash("npm run e2e:smoke")),
            Some("npm run e2e:smoke".to_owned())
        );
        // R28, R31: a pipe and a redirect that writes a file have none; a stream joined to
        // another or written to /dev/null keeps it.
        for command in [
            "node -e 1 | cat",
            "printf a > nl.txt",
            "echo a >> /tmp/log.txt",
            "echo x > $OUT",
            "cmd 2> err.txt",
            "grep -E 'a|b' x.txt || echo none",
            "npm test; npm run lint",
            "npm ci && npm test",
            "echo $(date)",
        ] {
            assert_eq!(always_for(&bash(command)), None, "{command}");
        }
        for command in [
            "npm test 2>&1",
            "npm test > /dev/null",
            "npm test 2> /dev/null",
            "echo '>' x",
            "echo \"a; b\"",
        ] {
            assert_eq!(
                always_for(&bash(command)),
                Some(command.to_owned()),
                "{command}"
            );
        }
        assert_eq!(always_for(&bash("git add -A\ngit commit")), None, "R13");
        assert_eq!(
            always_for(&HeldCall::WebSearch),
            None,
            "D6: entries are commands"
        );
        assert_eq!(
            always_for(&HeldCall::Edit {
                path: "/a".to_owned()
            }),
            None
        );
    }

    #[test]
    fn an_always_entry_must_be_a_word_prefix() {
        let held = "npm run e2e:smoke";
        let exact = always_entry(held, held).unwrap();
        assert_eq!(
            (
                exact.text.as_str(),
                exact.match_,
                exact.granted,
                exact.source
            ),
            (held, AllowMatch::Exact, true, AllowSource::SetHere)
        );
        let prefix = always_entry(held, "npm run").unwrap();
        assert_eq!(
            (
                prefix.text.as_str(),
                prefix.match_,
                prefix.granted,
                prefix.source
            ),
            ("npm run", AllowMatch::Prefix, true, AllowSource::SetHere)
        );
        assert_eq!(
            always_entry(held, "npm").unwrap().match_,
            AllowMatch::Prefix
        );
        assert_eq!(always_entry(held, "  npm run  ").unwrap().text, "npm run");
        assert_eq!(
            always_entry(held, "npm run e2e"),
            Err(AllowError::NotAWordPrefix)
        );
        assert_eq!(
            always_entry(held, "npm ru"),
            Err(AllowError::NotAWordPrefix)
        );
        assert_eq!(
            always_entry(held, "npm run e2e:smoke --x"),
            Err(AllowError::NotAWordPrefix)
        );
        assert_eq!(always_entry(held, "yarn"), Err(AllowError::NotAWordPrefix));
        assert_eq!(always_entry(held, " "), Err(AllowError::Empty));
        assert_eq!(always_entry(held, "npm *"), Err(AllowError::Star));
        // R59: no prefix that starts with an assignment or a builtin that changes the shell.
        assert_eq!(
            always_entry("X=1 npm test", "X=1"),
            Err(AllowError::ChangesTheShell)
        );
        assert_eq!(
            always_entry("X=1 npm test", "X=1 npm"),
            Err(AllowError::ChangesTheShell)
        );
        assert_eq!(
            always_entry("X=1 npm test", "X=1 npm test").unwrap().match_,
            AllowMatch::Exact,
            "the exact command is that one command"
        );
        // R62: the first word is checked as the shell reads it: a quoted one is no plain word.
        assert_eq!(
            always_entry("'export' X=1 y", "'export'"),
            Err(AllowError::ChangesTheShell)
        );
        assert_eq!(
            always_entry("declare -x X=1", "declare"),
            Err(AllowError::ChangesTheShell)
        );
        for held in ["export X=1", "source ./env.sh", ". ./env.sh"] {
            let first = held.split_whitespace().next().unwrap();
            assert_eq!(
                always_entry(&format!("{held} y"), first),
                Err(AllowError::ChangesTheShell),
                "{held}"
            );
        }
        // `eval` is also a runner (Task 10): the runner check refuses it first.
        assert_eq!(always_entry("eval x y", "eval"), Err(AllowError::Runner));
        // R13, Review Focus 2: no cut ends on an operator, no wider entry of a glob command.
        assert_eq!(
            always_entry("npm run lint && npm test", "npm run lint &&"),
            Err(AllowError::EndsOnOperator("&&"))
        );
        assert_eq!(
            always_entry("rm -f build/*.tmp", "rm"),
            Err(AllowError::Star)
        );
        assert_eq!(
            always_entry("a\nb", "a"),
            Err(AllowError::LineBreak),
            "a held command with a line break has no Always"
        );
    }

    /// P3 Task 10 (R62 minor, D15, R7): an Always cut to one word that is a command runner or an
    /// interpreter would grant every command: refused, each of the listed words.
    #[test]
    fn a_runner_word_alone_is_refused_as_always() {
        for runner in [
            "bash", "sh", "zsh", "dash", "ksh", "fish", "env", "time", "nice", "nohup", "xargs",
            "sudo", "su", "doas", "setsid", "busybox", "ssh", "watch", "timeout", "stdbuf",
            "command", "builtin", "exec", "eval", "node", "python", "python3", "perl", "ruby",
            "npx",
        ] {
            assert_eq!(
                always_entry(&format!("{runner} x.js"), runner),
                Err(AllowError::Runner),
                "{runner}"
            );
        }
    }

    /// Ruling R7: an Always cut that holds a runner word would grant every command the runner
    /// starts: refused. The whole held command is an exact entry, whatever it holds.
    #[test]
    fn an_always_cut_that_names_a_runner_is_refused() {
        for (held, cut) in [
            ("/usr/bin/env node x.js", "/usr/bin/env"),
            ("./bash x.sh", "./bash"),
            ("bash -c x", "bash -c"),
            ("sudo -n ls", "sudo -n"),
            ("env -u X ls", "env -u X"),
            ("env sh x", "env sh"),
            ("sudo bash x", "sudo bash"),
            ("timeout 5 bash x", "timeout 5 bash"),
            ("FOO=1 bash x.sh", "FOO=1 bash"),
            ("node x.js --flag", "node x.js"),
            ("npx vitest run", "npx vitest"),
            ("time ls", "time"),
        ] {
            assert_eq!(always_entry(held, cut), Err(AllowError::Runner), "{cut}");
        }
        for held in [
            "node x.js --flag",
            "npx tsc --noEmit",
            "env -u X ls",
            "node -e \"console.log(3)\"",
            "bash x.sh",
        ] {
            let entry = always_entry(held, held).unwrap();
            assert_eq!(
                (entry.text.as_str(), entry.match_),
                (held, AllowMatch::Exact)
            );
        }
        assert_eq!(
            always_entry("npm run lint x", "npm run").unwrap().match_,
            AllowMatch::Prefix
        );
        assert_eq!(
            always_for(&bash("node x.js --flag")).as_deref(),
            Some("node x.js --flag")
        );
    }

    /// P3 Task 10 (R62 minor, D15): a reserved word, or `read`, `mapfile`, `readarray`, leads a
    /// part that no rule names, as a builtin does.
    #[test]
    fn time_and_read_lead_no_rule() {
        for command in [
            "time export PATH=./bin; git status",
            "read PATH; git status",
            "mapfile -t PATH; git status",
            "readarray PATH; git status",
            "! git status",
            "if git status",
            "then git status",
            "else git status",
            "elif git status",
            "fi",
            "for x",
            "while git status",
            "until git status",
            "do git status",
            "done",
            "case x",
            "esac",
            "select x",
            "function f",
            "{ git status",
            "}",
            "[[ x",
            "]] x",
            "coproc git status",
            "X=1 time git status",
        ] {
            assert_eq!(rules(command), None, "{command}");
        }
        assert_eq!(
            always_entry("time git status", "time"),
            Err(AllowError::Runner)
        );
        assert_eq!(
            always_entry("read PATH", "read"),
            Err(AllowError::ChangesTheShell)
        );
        assert_eq!(rules("git status"), owned(&["Bash(git status)"]));
    }

    /// P3 Task 10 (R62 minor): `mcp__<server>` with no tool part would name a whole server.
    #[test]
    fn an_mcp_server_with_no_tool_has_no_rule() {
        let mcp = |tool: &str| HeldCall::Mcp {
            tool: tool.to_owned(),
        };
        for tool in ["mcp__github", "mcp__github__", "mcp____x", "mcp__"] {
            assert_eq!(rule_for(&mcp(tool), Path::new(WORKTREE)), None, "{tool}");
        }
        assert_eq!(
            rule_for(&mcp("mcp__github__create_issue"), Path::new(WORKTREE)),
            owned(&["mcp__github__create_issue"])
        );
    }

    /// A resume a store before Task 6 holds names one rule as a string: it reads as that rule;
    /// a grant written now reads back as itself.
    #[test]
    fn a_stored_rule_reads_as_a_grant() {
        use super::Grant;
        use crate::domain::item::PendingWork;
        let resume = |rule: serde_json::Value| -> PendingWork {
            serde_json::from_value(json!({"type": "resume", "sessionId": "s-1", "text": "Go.",
                "rule": rule}))
            .unwrap()
        };
        let rule_of = |work: PendingWork| match work {
            PendingWork::Resume { rule, .. } => rule,
            PendingWork::Restart { .. } => panic!("a resume"),
        };
        assert_eq!(
            rule_of(resume(json!("Bash(npm test)"))),
            Some(Grant::Rules(vec!["Bash(npm test)".to_owned()]))
        );
        assert_eq!(rule_of(resume(json!(null))), None);
        for grant in [
            Grant::SafeAuto,
            Grant::Rules(vec!["Bash(a)".to_owned(), "Bash(b)".to_owned()]),
        ] {
            let written = serde_json::to_value(&grant).unwrap();
            assert_eq!(rule_of(resume(written)), Some(grant));
        }
    }
}
