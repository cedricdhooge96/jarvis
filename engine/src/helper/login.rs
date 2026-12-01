//! The `login` and `input` frames (helper protocol 7, user-flow P5 D7): a tool signed in with
//! its own sign-in, by a recipe this helper owns. The controller names only the tool.
//!
//! The recipes are the tools' own (D7, checked as C1 and C2): `claude auth login --claudeai`
//! and `gh auth login --hostname github.com --web --git-protocol https --skip-ssh-key --scopes
//! project`, each with the program of the last probe. No recipe runs `gh auth setup-git` or
//! writes `~/.gitconfig` (P5-R12: C3 showed the engine's own git commands carry their
//! credentials on their command line). Each runs as an `install` does (`exec`): in a session
//! of its own with no terminal, at most [`SIGN_IN_TIMEOUT`], its whole group stopped by
//! `cancel`, the timeout and the helper's exit, its `out` frames whole lines with each line
//! that holds a secret dropped, and the terminal's escapes (Claude's OSC-8 link) taken out.
//!
//! [`PromptReader`] reads each output line for the address and the one-time code, and each new
//! fact goes out as one `prompt` frame with all that is known so far. Only the exact addresses
//! the shell's opener takes are relayed (P5-R13, `domain::tools::sign_in_address`, which the
//! engine applies again to each `prompt`): `https://github.com/login/device`, and
//! `https://claude.ai/oauth/authorize` with any query (C1). Claude's sign-in then waits for the
//! code the page shows (`<code>#<state>`), which the user pastes: an `input` writes it to the
//! sign-in's stdin as one line. gh's reads no stdin (`/dev/null`): the user types its code in
//! the browser, and gh polls. A refused `input` names no call, so the sign-in goes on. A line
//! of output that holds a code written to the sign-in never leaves the helper ([`Written`]).
//! Claude's recipe sets `BROWSER=true`: the real `claude` runs `$BROWSER <url>` itself (with
//! another address than the one it prints), and only the HUD opens the printed one.

use std::collections::HashMap;
use std::ffi::OsString;
use std::path::PathBuf;
#[cfg(unix)]
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use tokio::io::AsyncWriteExt as _;
use tokio::process::ChildStdin;
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinSet;

use super::exec::{self, Limits, Refusal, Sink, Started};
use super::probe::ProbedTool;
use crate::domain::tools::{self, Tool};
use crate::host::protocol::{HelperErrorCode, HelperReply};

/// How long a sign-in may run before its group is stopped (D6).
pub(crate) const SIGN_IN_TIMEOUT: Duration = Duration::from_mins(10);

/// What gh prints before its one-time code (C2).
const GH_CODE_MARK: &str = "one-time code: ";

const CLAUDE_ARGS: [&str; 3] = ["auth", "login", "--claudeai"];

const GH_ARGS: [&str; 10] = [
    "auth",
    "login",
    "--hostname",
    "github.com",
    "--web",
    "--git-protocol",
    "https",
    "--skip-ssh-key",
    "--scopes",
    "project",
];

/// Frames a sign-in's output queues for the reader that finds its prompts.
const OUT_QUEUE: usize = 64;

/// One tool's sign-in on this machine: the probed program, its fixed arguments, and whether
/// it reads the user's code on stdin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Recipe {
    pub(crate) program: PathBuf,
    pub(crate) args: Vec<&'static str>,
    /// Variables set for it.
    pub(crate) env: Vec<(&'static str, &'static str)>,
    pub(crate) reads_code: bool,
    /// Its `PATH`: the one the last probe searched (issue #24); none keeps the helper's own.
    pub(crate) path: Option<OsString>,
}

impl Recipe {
    /// This recipe with `path` as its `PATH` ([`Recipe::path`]).
    #[must_use]
    pub(crate) fn on_path(self, path: Option<OsString>) -> Self {
        Self { path, ..self }
    }
}

/// Claude Code's sign-in runs `$BROWSER <url>` itself, and opens another address than the one
/// it prints (review M5, checked with the real `claude`): `true`, a no-op on Linux and macOS,
/// opens nothing, so only the HUD opens the printed address, through the shell's opener.
const NO_BROWSER: (&str, &str) = ("BROWSER", "true");

/// The sign-in of `tool` with the last probe's `tools`.
///
/// # Errors
/// `not_found` when the last probe found no such program.
pub(crate) fn recipe<S: std::hash::BuildHasher>(
    tool: Tool,
    tools: &HashMap<ProbedTool, PathBuf, S>,
) -> Result<Recipe, Refusal> {
    let (probed, name, args, env, reads_code) = match tool {
        Tool::Claude => (
            ProbedTool::Claude,
            "claude",
            CLAUDE_ARGS.to_vec(),
            vec![NO_BROWSER],
            true,
        ),
        Tool::Gh => (ProbedTool::Gh, "gh", GH_ARGS.to_vec(), Vec::new(), false),
    };
    let program = tools.get(&probed).cloned().ok_or_else(|| {
        Refusal::new(
            HelperErrorCode::NotFound,
            format!("{name} was not found by the last probe"),
        )
    })?;
    Ok(Recipe {
        program,
        args,
        env,
        reads_code,
        path: None,
    })
}

/// Why an `input` is refused: no running call of its id reads stdin.
#[must_use]
pub(crate) fn input_refusal() -> Refusal {
    Refusal::new(
        HelperErrorCode::Refused,
        "no running call of this id reads stdin".to_owned(),
    )
}

/// Starts `recipe` in a session of its own, in the home folder, its stdin a pipe when it
/// reads the user's code (returned, for [`run`]), else `/dev/null`.
///
/// # Errors
/// The spawn failed.
#[cfg(unix)]
pub(crate) fn start(recipe: &Recipe) -> std::io::Result<(Started, Option<ChildStdin>)> {
    let command = command(recipe);
    let stdin = if recipe.reads_code {
        Stdio::piped()
    } else {
        Stdio::null()
    };
    let mut started = exec::spawn_in_session_with(command, stdin)?;
    let pipe = started.take_stdin();
    Ok((started, pipe))
}

/// `recipe` as the command [`start`] spawns: the program, its arguments and variables, in
/// the home folder.
#[cfg(unix)]
fn command(recipe: &Recipe) -> tokio::process::Command {
    let mut command = tokio::process::Command::new(&recipe.program);
    command.args(&recipe.args).envs(recipe.env.iter().copied());
    if let Some(path) = &recipe.path {
        command.env("PATH", path);
    }
    if let Some(home) = std::env::home_dir() {
        command.current_dir(home);
    }
    command
}

/// No sign-in runs off Unix (a Windows machine is phase 4).
///
/// # Errors
/// Always.
#[cfg(not(unix))]
pub(crate) fn start(_recipe: &Recipe) -> std::io::Result<(Started, Option<ChildStdin>)> {
    Err(std::io::Error::other(
        "no sign-in recipe runs on this system",
    ))
}

/// One running sign-in: its call id, its tool and the grace of its stop.
#[derive(Debug, Clone)]
pub(crate) struct Run {
    pub(crate) id: String,
    pub(crate) tool: Tool,
    pub(crate) grace: Duration,
}

/// The codes the helper wrote to a sign-in's stdin (review M1): a line of its output that
/// holds one never leaves the helper, so a sign-in that echoes the code (in an error line)
/// puts it in no frame and no tail.
#[derive(Debug, Clone, Default)]
pub(crate) struct Written(Arc<Mutex<Vec<String>>>);

impl Written {
    /// Adds `code`, before it is written.
    pub(crate) fn add(&self, code: &str) {
        exec::lock(&self.0).push(code.to_owned());
    }

    /// Whether `line` holds a code written.
    fn in_line(&self, line: &str) -> bool {
        exec::lock(&self.0)
            .iter()
            .any(|code| line.contains(code.as_str()))
    }
}

/// Runs a started sign-in to its end: its output as `out` frames (whole lines, redacted, no
/// terminal escapes) and a `prompt` frame per new fact [`PromptReader`] finds, each code from
/// `codes` written to its stdin as one line; stopped at [`SIGN_IN_TIMEOUT`] or when `stop`
/// fires. Its `exit` comes after its last `out` and `prompt`.
pub(crate) async fn run(
    run: Run,
    (started, stdin): (Started, Option<ChildStdin>),
    mut codes: mpsc::UnboundedReceiver<String>,
    stop: oneshot::Receiver<()>,
    frames: mpsc::Sender<HelperReply>,
) -> HelperReply {
    // A `JoinSet`, so dropping this future (the helper's exit) drops the stdin writer and the
    // prompt reader too.
    let mut helpers = JoinSet::new();
    let written = Written::default();
    let writing = written.clone();
    let writer = stdin.map(|mut pipe| {
        helpers.spawn(async move {
            while let Some(code) = codes.recv().await {
                writing.add(&code);
                let line = format!("{code}\n");
                if pipe.write_all(line.as_bytes()).await.is_err() || pipe.flush().await.is_err() {
                    // The sign-in ended or closed its stdin: no one reads the code.
                    return;
                }
            }
        })
    });
    let (out, outs) = mpsc::channel(OUT_QUEUE);
    helpers.spawn(relay(run.id.clone(), run.tool, written, outs, frames));
    let limits = Limits {
        timeout: SIGN_IN_TIMEOUT,
        grace: run.grace,
    };
    let reply = exec::run(run.id, started, limits, stop, Sink::Redacted(out)).await;
    if let Some(writer) = writer {
        writer.abort();
    }
    // The readers' senders went with the run: the relay ends once it has sent the rest.
    while helpers.join_next().await.is_some() {}
    reply
}

/// Passes each `out` frame on without the terminal's escapes, and sends a `prompt` after each
/// line that told [`PromptReader`] something new.
async fn relay(
    id: String,
    tool: Tool,
    written: Written,
    mut outs: mpsc::Receiver<HelperReply>,
    frames: mpsc::Sender<HelperReply>,
) {
    let mut reader = PromptReader::new(tool);
    while let Some(frame) = outs.recv().await {
        let HelperReply::Out { stream, base64, .. } = frame else {
            continue;
        };
        let Ok(bytes) = STANDARD.decode(base64) else {
            continue;
        };
        let text = String::from_utf8_lossy(&bytes);
        let mut learned = false;
        let mut kept = String::with_capacity(text.len());
        for line in text.split_inclusive(['\n', '\r']) {
            if written.in_line(line) {
                continue;
            }
            learned |= reader.line(line);
            kept.push_str(line);
        }
        let plain = plain(&kept);
        if !plain.is_empty() {
            let out = HelperReply::Out {
                id: id.clone(),
                stream,
                base64: STANDARD.encode(plain.as_bytes()),
            };
            if frames.send(out).await.is_err() {
                return;
            }
        }
        if learned {
            let (url, code) = reader.prompt();
            let prompt = HelperReply::Prompt {
                id: id.clone(),
                url,
                code,
            };
            if frames.send(prompt).await.is_err() {
                return;
            }
        }
    }
}

/// `text` without a terminal's escapes: OSC sequences (an OSC-8 link's, ended by BEL or ST)
/// and CSI sequences (colours, cursor moves).
fn plain(text: &str) -> String {
    let mut kept = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\u{1b}' {
            kept.push(c);
            continue;
        }
        match chars.next() {
            Some(']') => {
                while let Some(c) = chars.next() {
                    if c == '\u{7}' {
                        break;
                    }
                    if c == '\u{1b}' && chars.peek() == Some(&'\\') {
                        chars.next();
                        break;
                    }
                }
            }
            Some('[') => {
                for c in chars.by_ref() {
                    if ('\u{40}'..='\u{7e}').contains(&c) {
                        break;
                    }
                }
            }
            _ => {}
        }
    }
    kept
}

/// What a sign-in's output told the user so far: the address to open and the one-time code,
/// each only once it is the exact shape its tool prints (C1, C2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PromptReader {
    tool: Tool,
    url: Option<String>,
    code: Option<String>,
}

impl PromptReader {
    pub(crate) fn new(tool: Tool) -> Self {
        Self {
            tool,
            url: None,
            code: None,
        }
    }

    /// Reads one output line; true when it named an address or a code not known before.
    pub(crate) fn line(&mut self, line: &str) -> bool {
        let mut learned = false;
        if let Some(url) = addresses(line).find(|url| self.takes(url))
            && self.url.as_deref() != Some(url.as_str())
        {
            self.url = Some(url);
            learned = true;
        }
        if self.tool == Tool::Gh
            && let Some(code) = gh_code(line)
            && self.code.as_deref() != Some(code.as_str())
        {
            self.code = Some(code);
            learned = true;
        }
        learned
    }

    /// The address and the code known so far.
    pub(crate) fn prompt(&self) -> (Option<String>, Option<String>) {
        (self.url.clone(), self.code.clone())
    }

    /// Whether `url` is the sign-in address of this reader's tool (`tools::sign_in_address`).
    fn takes(&self, url: &str) -> bool {
        tools::sign_in_address(self.tool, url)
    }
}

/// Each `http` or `https` address in `line`, up to the first space, quote or control
/// character after it (an OSC-8 link's BEL or ESC ends it).
fn addresses(line: &str) -> impl Iterator<Item = String> + '_ {
    line.match_indices("http").filter_map(move |(at, _)| {
        let rest = &line[at..];
        if !(rest.starts_with("https://") || rest.starts_with("http://")) {
            return None;
        }
        let end = rest
            .find(|c: char| {
                c.is_whitespace() || c.is_control() || matches!(c, '"' | '\'' | '<' | '>')
            })
            .unwrap_or(rest.len());
        Some(rest[..end].to_owned())
    })
}

/// gh's one-time code in `line`: the word after [`GH_CODE_MARK`], of `tools::one_time_code`'s
/// shape.
fn gh_code(line: &str) -> Option<String> {
    let rest = &line[line.find(GH_CODE_MARK)? + GH_CODE_MARK.len()..];
    let code = rest.split_whitespace().next()?;
    tools::one_time_code(code).then(|| code.to_owned())
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::path::PathBuf;

    use super::{PromptReader, recipe};
    use crate::domain::tools::GH_DEVICE_URL;
    use crate::domain::tools::Tool;
    use crate::helper::probe::ProbedTool;

    /// C2: gh's two lines, on stderr with no terminal, name the one-time code and the device
    /// address; each new fact is one `prompt`, with what is known so far.
    #[test]
    fn gh_sign_in_relays_its_one_time_code_and_url() {
        let mut reader = PromptReader::new(Tool::Gh);
        assert!(reader.line("! First copy your one-time code: 1A2B-3C4D"));
        assert_eq!(reader.prompt(), (None, Some("1A2B-3C4D".to_owned())));
        assert!(reader.line(
            "Open this URL to continue in your web browser: https://github.com/login/device"
        ));
        assert_eq!(
            reader.prompt(),
            (Some(GH_DEVICE_URL.to_owned()), Some("1A2B-3C4D".to_owned()))
        );
        assert!(
            !reader.line("! First copy your one-time code: 1A2B-3C4D"),
            "nothing new"
        );
        assert!(!reader.line("✓ Logged in as tester"));
        // Another page, or a code of another shape, is never relayed.
        let mut other = PromptReader::new(Tool::Gh);
        assert!(!other.line("Open this URL: https://github.com/someone/page"));
        assert!(!other.line("Open this URL: https://github.com/login/device/x"));
        assert!(!other.line("! First copy your one-time code: abcd-1234-xyz"));
        assert_eq!(other.prompt(), (None, None));
    }

    /// C1: Claude's address comes as an OSC-8 link to `https://claude.ai/oauth/authorize?…`
    /// with an opaque query; it is relayed whole, without the link's escapes, and no other
    /// address is.
    #[test]
    fn claude_sign_in_relays_its_url() {
        let url = "https://claude.ai/oauth/authorize?code=true&client_id=9d1c&state=Zx_9-a";
        let mut reader = PromptReader::new(Tool::Claude);
        assert!(!reader.line("Opening browser to sign in…"));
        assert!(!reader.line("If the browser didn't open, visit:"));
        let link = format!("\u{1b}]8;;{url}\u{7}{url}\u{1b}]8;;\u{7}");
        assert!(reader.line(&link));
        assert_eq!(reader.prompt(), (Some(url.to_owned()), None));
        assert!(!reader.line(&link), "nothing new");
        let st = format!("\u{1b}]8;;{url}\u{1b}\\{url}\u{1b}]8;;\u{1b}\\");
        let mut ended_by_st = PromptReader::new(Tool::Claude);
        assert!(ended_by_st.line(&st));
        assert_eq!(ended_by_st.prompt(), (Some(url.to_owned()), None));
        for foreign in [
            "visit: https://claude.ai.example.com/oauth/authorize?x=1",
            "visit: http://claude.ai/oauth/authorize?x=1",
            "visit: https://claude.ai/oauth/authorize/../x?x=1",
            "visit: https://claude.ai/login?x=1",
            "visit: https://user@claude.ai/oauth/authorize?x=1",
        ] {
            let mut reader = PromptReader::new(Tool::Claude);
            assert!(!reader.line(foreign), "{foreign}");
        }
    }

    /// D7, P5-R12: the recipes are the tools' own sign-ins with the probed program, and gh's
    /// never sets up git; Claude's reads the pasted code on stdin, gh's reads nothing.
    #[test]
    fn a_gh_sign_in_runs_no_setup_git_and_writes_no_gitconfig() {
        let tools = HashMap::from([
            (ProbedTool::Gh, PathBuf::from("/opt/gh")),
            (ProbedTool::Claude, PathBuf::from("/opt/claude")),
        ]);
        let gh = recipe(Tool::Gh, &tools).unwrap();
        assert_eq!(gh.program, PathBuf::from("/opt/gh"));
        assert_eq!(
            gh.args,
            [
                "auth",
                "login",
                "--hostname",
                "github.com",
                "--web",
                "--git-protocol",
                "https",
                "--skip-ssh-key",
                "--scopes",
                "project"
            ]
        );
        assert!(!gh.args.contains(&"setup-git"));
        assert!(!gh.reads_code);
        let claude = recipe(Tool::Claude, &tools).unwrap();
        assert_eq!(claude.args, ["auth", "login", "--claudeai"]);
        assert!(claude.reads_code);
        let missing = recipe(Tool::Gh, &HashMap::new()).unwrap_err();
        assert_eq!(missing.message, "gh was not found by the last probe");
    }

    /// Review M5: the real claude runs `$BROWSER <url>` itself (and opens another address than
    /// the one it prints); its recipe sets `BROWSER` to `true`, a no-op on Linux and macOS, so
    /// only the HUD opens the printed address. gh's recipe sets nothing.
    #[cfg(unix)]
    #[test]
    fn the_claude_recipe_opens_no_browser_of_its_own() {
        let tools = HashMap::from([
            (ProbedTool::Gh, PathBuf::from("/opt/gh")),
            (ProbedTool::Claude, PathBuf::from("/opt/claude")),
        ]);
        let claude = recipe(Tool::Claude, &tools).unwrap();
        assert_eq!(claude.env, [("BROWSER", "true")]);
        let command = super::command(&claude);
        let browser: Vec<_> = command
            .as_std()
            .get_envs()
            .filter(|(name, _)| *name == "BROWSER")
            .collect();
        assert_eq!(
            browser,
            [(
                std::ffi::OsStr::new("BROWSER"),
                Some(std::ffi::OsStr::new("true"))
            )]
        );
        assert_eq!(recipe(Tool::Gh, &tools).unwrap().env, []);
    }

    /// Issue #24: a sign-in runs on the `PATH` the last probe searched (an npm install of
    /// `claude` is an `env node` script that finds nvm's `node` there); with none, on the
    /// helper's own.
    #[cfg(unix)]
    #[test]
    fn a_sign_in_runs_on_the_probes_path() {
        let tools = HashMap::from([(ProbedTool::Claude, PathBuf::from("/opt/claude"))]);
        let path_of = |recipe: &super::Recipe| {
            super::command(recipe)
                .as_std()
                .get_envs()
                .find(|(name, _)| *name == "PATH")
                .and_then(|(_, value)| value.map(std::ffi::OsStr::to_owned))
        };
        let probed = recipe(Tool::Claude, &tools)
            .unwrap()
            .on_path(Some("/home/u/.nvm/bin:/usr/bin".into()));
        assert_eq!(path_of(&probed), Some("/home/u/.nvm/bin:/usr/bin".into()));
        let own = recipe(Tool::Claude, &tools).unwrap().on_path(None);
        assert_eq!(path_of(&own), None);
    }

    /// Review M1: a line of the sign-in's output that holds a code the helper wrote to its
    /// stdin (a sign-in that echoes it, in an error line) never leaves the helper.
    #[tokio::test]
    async fn a_line_with_a_pasted_code_is_dropped_from_the_output() {
        use base64::Engine as _;
        use base64::engine::general_purpose::STANDARD;

        use crate::host::protocol::{HelperReply, Stream};

        let written = super::Written::default();
        written.add("pasted-code#state-1");
        let (outs, received) = tokio::sync::mpsc::channel(8);
        let (frames, mut sent) = tokio::sync::mpsc::channel(8);
        let relay = tokio::spawn(super::relay(
            "l1".to_owned(),
            Tool::Claude,
            written,
            received,
            frames,
        ));
        let out = |text: &str| HelperReply::Out {
            id: "l1".to_owned(),
            stream: Stream::Stderr,
            base64: STANDARD.encode(text),
        };
        outs.send(out(
            "OAuth error: bad code pasted-code#state-1\nTry again\n",
        ))
        .await
        .unwrap();
        outs.send(out("echo: pasted-code#state-1\n")).await.unwrap();
        drop(outs);
        relay.await.unwrap();
        let mut text = String::new();
        while let Ok(frame) = sent.try_recv() {
            if let HelperReply::Out { base64, .. } = frame {
                text.push_str(&String::from_utf8(STANDARD.decode(base64).unwrap()).unwrap());
            }
        }
        assert_eq!(text, "Try again\n");
    }

    /// D6: a sign-in nobody finishes (the user closed the browser) is stopped after ten
    /// minutes, on the paused clock, and ends `timedOut`.
    #[cfg(unix)]
    #[tokio::test(start_paused = true)]
    async fn sign_in_times_out_after_ten_minutes() {
        use super::SIGN_IN_TIMEOUT;
        use crate::host::protocol::HelperReply;

        let waits = super::Recipe {
            program: PathBuf::from("/bin/sh"),
            args: vec!["-c", "echo 'Paste code here if prompted > '; read line"],
            env: Vec::new(),
            reads_code: true,
            path: None,
        };
        let (started, stdin) = super::start(&waits).unwrap();
        let (frames, _received) = tokio::sync::mpsc::channel(64);
        let (_stop, stopped) = tokio::sync::oneshot::channel();
        let (_input, codes) = tokio::sync::mpsc::unbounded_channel();
        let begun = tokio::time::Instant::now();
        let reply = super::run(
            super::Run {
                id: "l1".to_owned(),
                tool: Tool::Claude,
                grace: std::time::Duration::from_secs(5),
            },
            (started, stdin),
            codes,
            stopped,
            frames,
        )
        .await;
        let HelperReply::Exit { timed_out, .. } = reply else {
            panic!("{reply:?}");
        };
        assert!(timed_out);
        assert!(begun.elapsed() >= SIGN_IN_TIMEOUT, "{:?}", begun.elapsed());
    }
}
