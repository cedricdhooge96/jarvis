//! The first launch (user-flow P5, spec §5.3, boards 3.1 and 3.2): the two setup screens,
//! Machines and Repositories, that a new data folder shows before anything else.
//!
//! The first launch is a stored fact of the workspace, `workspace.setupPassed` (D1, P5-R1): the
//! HUD shows the two screens while it is none, and Continue or Skip on the Repositories screen
//! sends the command `setupPassed`, which [`take_setup_passed`] takes (desktop only, D2: the
//! gate refuses it from a remote device). A store of P4 opens with it set (the store's schema 10
//! migration), so an existing user sees no setup screens.
//!
//! The Machines screen's rules (P5 Task 2): whether Continue may go on ([`may_continue`]: one
//! ticked machine with the agent tool and the GitHub CLI both signed in, on the workspace's one
//! account, spec §5.3; agent tool accounts may differ, §10 rule 4), the desktop's ssh aliases
//! ([`ssh_aliases`], D15: each `Host` name of `~/.ssh/config` and its `Include` files that is no
//! pattern and no listed machine; [`include_patterns`] names the files the engine reads) and the
//! WSL candidates Jarvis proposes to tick ([`preticked`], D3, P5-R2: a proposal, never a host
//! until the user's Continue or tick). Each takes a domain value the boundary builds from the
//! snapshot's machines or the WSL look (Ruling P5-C1): no protocol or host type comes in.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use super::HudState;
use super::host::{AccountFit, HostName};
use super::ids::{InboxId, Timestamp};
use super::inbox::InboxDoc;
use super::rules::{Patch, Taking, noted, taken};

/// Whether the Machines screen's Continue may go on, and why not (spec §5.3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Continue {
    /// Continue may go on.
    pub ok: bool,
    /// Each reason it may not, in words.
    pub why: Vec<String>,
}

/// Where one tool stands on one machine, as Continue reads it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolReady {
    /// Not found.
    Missing,
    /// Found, not signed in.
    SignedOut,
    /// Found and signed in.
    SignedIn,
}

/// What Continue reads of one machine: its tick, its two tools and its GitHub account's fit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MachineReady {
    /// Its name.
    pub name: HostName,
    /// "Agents may run here".
    pub ticked: bool,
    /// The agent tool, Claude Code.
    pub claude: ToolReady,
    /// The code host's tool, the GitHub CLI.
    pub gh: ToolReady,
    /// Whether its GitHub sign-in is the workspace's account.
    pub account: AccountFit,
}

impl MachineReady {
    /// What this machine lacks to be the ready one, in words, in order: each tool's install or
    /// sign-in, then another GitHub account. Empty when it is ready, or when it is not ticked.
    fn lacks(&self) -> Vec<String> {
        if !self.ticked {
            return Vec::new();
        }
        let tool = |ready: ToolReady, name: &str| match ready {
            ToolReady::Missing => Some(format!("{}: install {name}.", self.name)),
            ToolReady::SignedOut => Some(format!("{}: sign in to {name}.", self.name)),
            ToolReady::SignedIn => None,
        };
        let account = match &self.account {
            AccountFit::Other { login, workspace } => Some(format!(
                "{} is signed in to GitHub as @{login}; Jarvis uses @{workspace}.",
                self.name
            )),
            AccountFit::Same | AccountFit::None => None,
        };
        let gh = match self.gh {
            ToolReady::SignedIn => None,
            ToolReady::Missing => Some(format!("{}: install the GitHub CLI.", self.name)),
            ToolReady::SignedOut => Some(format!("{}: sign in to GitHub.", self.name)),
        };
        [tool(self.claude, "Claude Code"), gh, account]
            .into_iter()
            .flatten()
            .collect()
    }
}

/// The one line of Continue with no ticked machine.
const TICK_ONE: &str = "Tick one machine.";

/// Whether the Machines screen's Continue may go on (spec §5.3, D3): one ticked machine whose
/// agent tool and GitHub CLI are both signed in, on the workspace's account; else each ticked
/// machine's lacks, in order ([`TICK_ONE`] with none ticked).
#[must_use]
pub fn may_continue(machines: &[MachineReady]) -> Continue {
    if machines
        .iter()
        .any(|machine| machine.ticked && machine.lacks().is_empty())
    {
        return Continue {
            ok: true,
            why: Vec::new(),
        };
    }
    let why: Vec<String> = machines.iter().flat_map(MachineReady::lacks).collect();
    Continue {
        ok: false,
        why: if why.is_empty() {
            vec![TICK_ONE.to_owned()]
        } else {
            why
        },
    }
}

/// What the read-only look found in one WSL distro (D3): its name and whether the agent tool is
/// there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DistroLook {
    /// The distro's name.
    pub distro: String,
    /// Whether the look found the agent tool in it.
    pub has_agent_tool: bool,
}

/// The WSL distros Jarvis proposes to tick (D3, P5-R2): those whose look found the agent tool.
/// A proposal only: no distro is a machine until the user's Continue or tick sends `hosts.set`.
#[must_use]
pub fn preticked(looks: &[DistroLook]) -> Vec<String> {
    looks
        .iter()
        .filter(|look| look.has_agent_tool)
        .map(|look| look.distro.clone())
        .collect()
}

/// Jarvis's own tick proposal for a listed machine (P5-C6, board 3.1): the local machine is
/// proposed unticked once its probe found no agent tool (`has_agent_tool` `Some(false)`), with
/// why; every other machine, and the local one before its probe, ticked. A proposal only: the
/// stored tick stays the user's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TickProposal {
    /// The tick Jarvis proposes.
    pub agents: bool,
    /// Why it proposes no tick.
    pub why: Option<String>,
}

/// [`TickProposal`] of machine `name`, `local` or not.
#[must_use]
pub fn proposed_tick(name: &HostName, local: bool, has_agent_tool: Option<bool>) -> TickProposal {
    if local && has_agent_tool == Some(false) {
        TickProposal {
            agents: false,
            why: Some(format!(
                "{name} has no agent tool: install Claude Code to run agents here."
            )),
        }
    } else {
        TickProposal {
            agents: true,
            why: None,
        }
    }
}

/// The words of one ssh config value: split on whitespace, a `"…"` kept whole; none when a
/// quote is left open.
fn words(text: &str) -> Option<Vec<String>> {
    let mut words = Vec::new();
    let mut word = String::new();
    let (mut quoted, mut in_word) = (false, false);
    for letter in text.chars() {
        match letter {
            '"' => {
                quoted = !quoted;
                in_word = true;
            }
            letter if letter.is_whitespace() && !quoted => {
                if in_word {
                    words.push(std::mem::take(&mut word));
                    in_word = false;
                }
            }
            letter => {
                word.push(letter);
                in_word = true;
            }
        }
    }
    if quoted {
        return None;
    }
    if in_word {
        words.push(word);
    }
    Some(words)
}

/// Each directive of an ssh config's `text`: its keyword in lower case and its words (a
/// keyword is followed by whitespace or `=`); comments and blank lines left out. None when a
/// line does not parse.
fn directives(text: &str) -> Option<Vec<(String, Vec<String>)>> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(|line| {
            let end = line
                .find(|letter: char| letter.is_whitespace() || letter == '=')
                .unwrap_or(line.len());
            let (keyword, rest) = line.split_at(end);
            let rest = rest.trim_start();
            let rest = rest.strip_prefix('=').unwrap_or(rest);
            Some((keyword.to_ascii_lowercase(), words(rest)?))
        })
        .collect()
}

/// The paths and patterns the `Include` lines of an ssh config's `text` name, in order, as
/// written (relative to `~/.ssh`, or `~/…`, or absolute): the engine reads those files. None
/// when the text does not parse, or an `Include` names nothing.
#[must_use]
pub fn include_patterns(text: &str) -> Option<Vec<String>> {
    let mut patterns = Vec::new();
    for (keyword, args) in directives(text)? {
        if keyword == "include" {
            if args.is_empty() {
                return None;
            }
            patterns.extend(args);
        }
    }
    Some(patterns)
}

/// The desktop's ssh aliases (D15): each name of a `Host` line of `config_text`, then of the
/// `includes` (each included file's path and text, as the engine read them), that holds no `*`,
/// `?` or `!` and is not one of `listed` (the listed machines' names and ssh aliases), each
/// once, in order. A file that does not parse (a quote left open, a `Host` with no name) gives
/// none at all.
#[must_use]
pub fn ssh_aliases(
    config_text: &str,
    includes: &[(PathBuf, String)],
    listed: &[String],
) -> Vec<String> {
    let texts = std::iter::once(config_text).chain(includes.iter().map(|(_, text)| text.as_str()));
    let mut aliases: Vec<String> = Vec::new();
    for text in texts {
        let Some(directives) = directives(text) else {
            return Vec::new();
        };
        for (keyword, names) in directives {
            if keyword != "host" {
                continue;
            }
            if names.is_empty() {
                return Vec::new();
            }
            for name in names {
                let pattern = name.contains(['*', '?', '!']);
                if !pattern && !listed.contains(&name) && !aliases.contains(&name) {
                    aliases.push(name);
                }
            }
        }
    }
    aliases
}

/// The note of a `setupPassed` command taken when setup had passed already.
pub(crate) const ALREADY_PASSED: &str = "setup had passed already";

/// What a `setupPassed` command doc `id` does at `taken_at`: the workspace's `setupPassed`
/// becomes `taken_at`, so the HUD leaves the first launch; when it was set already, the doc is
/// taken with [`ALREADY_PASSED`] and the first time stays.
pub(crate) fn take_setup_passed(
    state: &HudState,
    id: &InboxId,
    doc: &InboxDoc,
    taken_at: &Timestamp,
) -> Taking {
    if state.workspace.setup_passed.is_some() {
        return noted(id, doc, taken_at, Some(ALREADY_PASSED));
    }
    let mut next = state.clone();
    next.workspace.setup_passed = Some(taken_at.clone());
    Taking::Taken(Patch {
        state: Some(next),
        inbox: taken(id, doc, taken_at, None),
        ..Patch::default()
    })
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::{
        ALREADY_PASSED, Continue, DistroLook, MachineReady, ToolReady, include_patterns,
        may_continue, preticked, proposed_tick, ssh_aliases, take_setup_passed,
    };
    use crate::domain::rules::Taking;
    use crate::domain::{AccountFit, HostName, HudState, InboxDoc, InboxId, Timestamp};

    fn ready(name: &str, ticked: bool, claude: ToolReady, gh: ToolReady) -> MachineReady {
        MachineReady {
            name: HostName::new(name).unwrap(),
            ticked,
            claude,
            gh,
            account: AccountFit::Same,
        }
    }

    /// Spec §5.3: Continue needs one ticked machine with the agent tool and the GitHub CLI
    /// both signed in, on the workspace's account; each other machine says what it lacks.
    #[test]
    fn continue_needs_one_ticked_machine_with_both_tools_signed_in() {
        use ToolReady::{Missing, SignedIn, SignedOut};
        let none = may_continue(&[]);
        assert_eq!(
            none,
            Continue {
                ok: false,
                why: vec!["Tick one machine.".to_owned()]
            }
        );
        let lacking = may_continue(&[
            ready("Desktop", true, Missing, SignedOut),
            ready("Ubuntu", true, SignedOut, SignedIn),
            ready("Box", false, SignedIn, SignedIn),
        ]);
        assert!(!lacking.ok);
        assert_eq!(
            lacking.why,
            [
                "Desktop: install Claude Code.",
                "Desktop: sign in to GitHub.",
                "Ubuntu: sign in to Claude Code.",
            ]
        );
        let mut other = ready("Ubuntu", true, SignedIn, SignedIn);
        other.account = AccountFit::Other {
            login: "someone-else".to_owned(),
            workspace: "reviewer-a".to_owned(),
        };
        let two_accounts = may_continue(&[other.clone()]);
        assert_eq!(
            two_accounts.why,
            ["Ubuntu is signed in to GitHub as @someone-else; Jarvis uses @reviewer-a."]
        );
        let ok = may_continue(&[
            ready("Desktop", true, Missing, Missing),
            ready("Laptop", true, SignedIn, SignedIn),
        ]);
        assert_eq!(
            ok,
            Continue {
                ok: true,
                why: Vec::new()
            }
        );
    }

    /// D5, §10 rule 4: only the code host's account must be one; two machines signed in to
    /// Claude Code as two accounts may both run agents.
    #[test]
    fn agent_tool_accounts_may_differ() {
        let machines = [
            ready("Desktop", true, ToolReady::SignedIn, ToolReady::SignedIn),
            ready("Ubuntu", true, ToolReady::SignedIn, ToolReady::SignedIn),
        ];
        // Their agent tool accounts are not part of the rule at all: only the GitHub fit is.
        assert!(may_continue(&machines).ok);
        assert!(
            crate::domain::account_refusal(
                &[
                    crate::domain::GithubSignIn {
                        name: HostName::new("Desktop").unwrap(),
                        ticked: true,
                        login: Some("reviewer-a".to_owned()),
                    },
                    crate::domain::GithubSignIn {
                        name: HostName::new("Ubuntu").unwrap(),
                        ticked: true,
                        login: Some("reviewer-a".to_owned()),
                    },
                ],
                &HostName::new("Ubuntu").unwrap()
            )
            .is_none()
        );
    }

    /// D15: each `Host` line's names, but a pattern (`*`, `?`, `!`) and an alias already
    /// listed as a machine (by name or by its alias); a `Match` block and other keywords give
    /// none; each alias once, in order.
    #[test]
    fn ssh_aliases_skip_patterns_and_listed_hosts() {
        let config = "# mine\nHost *\n  ServerAliveInterval 30\nHost box build-?\n  HostName 10.0.0.2\nhost=\"pi\" !bad\nHost  laptop box\nMatch host x\nHost listed\n";
        let listed = ["listed".to_owned()];
        assert_eq!(ssh_aliases(config, &[], &listed), ["box", "pi", "laptop"]);
    }

    /// D15: the `Include` files' aliases come too; the engine reads the files the patterns
    /// name ([`include_patterns`]).
    #[test]
    fn ssh_aliases_follow_includes() {
        let config = "Include config.d/*\nInclude ~/.ssh/work \"other file\"\nHost home\n";
        assert_eq!(
            include_patterns(config),
            Some(vec![
                "config.d/*".to_owned(),
                "~/.ssh/work".to_owned(),
                "other file".to_owned()
            ])
        );
        let included = [(
            PathBuf::from("/home/me/.ssh/config.d/work"),
            "Host build\n  User me\nHost home\n".to_owned(),
        )];
        assert_eq!(ssh_aliases(config, &included, &[]), ["home", "build"]);
    }

    /// D15: a file that does not parse (a quote left open, a `Host` with no name) gives no
    /// alias at all, the main file's or an included one's.
    #[test]
    fn a_broken_ssh_config_gives_no_aliases() {
        assert_eq!(
            ssh_aliases("Host box\nHost \"open\n", &[], &[]),
            Vec::<String>::new()
        );
        assert_eq!(ssh_aliases("Host\n", &[], &[]), Vec::<String>::new());
        let broken = [(PathBuf::from("/h/.ssh/x"), "Host \"cut".to_owned())];
        assert_eq!(
            ssh_aliases("Host box\n", &broken, &[]),
            Vec::<String>::new()
        );
        assert_eq!(include_patterns("Include \"open"), None);
    }

    /// P5-C6, board 3.1: the local machine is proposed unticked once its probe found no agent
    /// tool, with why; before its probe, and any other machine, it is proposed ticked.
    #[test]
    fn this_machine_without_an_agent_tool_is_proposed_unticked() {
        let name = HostName::new("This PC").unwrap();
        let off = proposed_tick(&name, true, Some(false));
        assert!(!off.agents);
        assert_eq!(
            off.why.as_deref(),
            Some("This PC has no agent tool: install Claude Code to run agents here.")
        );
        assert!(proposed_tick(&name, true, Some(true)).agents);
        assert!(proposed_tick(&name, true, None).agents);
        assert!(proposed_tick(&name, false, Some(false)).agents);
    }

    /// D3 (P5-R2): Jarvis proposes to tick a WSL candidate only where its read-only look found
    /// the agent tool; the proposal is the distros' names, no host.
    #[test]
    fn a_candidate_with_claude_is_preticked() {
        let looks = [
            DistroLook {
                distro: "Ubuntu".to_owned(),
                has_agent_tool: true,
            },
            DistroLook {
                distro: "Debian".to_owned(),
                has_agent_tool: false,
            },
        ];
        assert_eq!(preticked(&looks), ["Ubuntu"]);
    }

    fn command() -> InboxDoc {
        serde_json::from_str(include_str!(
            "../../../fixtures/samples/inbox-command-setup-passed.json"
        ))
        .unwrap()
    }

    #[test]
    fn setup_passed_sets_the_workspaces_time_once() {
        let id = InboxId::new("1795770000000-command-a").unwrap();
        let at = Timestamp::new("2026-11-27T10:00:01.000Z").unwrap();
        let Taking::Taken(patch) = take_setup_passed(&HudState::default(), &id, &command(), &at)
        else {
            panic!("not taken");
        };
        let next = patch.state.unwrap();
        assert_eq!(next.workspace.setup_passed, Some(at.clone()));

        let later = Timestamp::new("2026-11-27T11:00:00.000Z").unwrap();
        let Taking::Taken(again) = take_setup_passed(&next, &id, &command(), &later) else {
            panic!("not taken");
        };
        assert_eq!(again.state, None, "the first time stays");
        let note = match &again.inbox[&id] {
            InboxDoc::Command { note, .. } => note.clone(),
            _ => None,
        };
        assert_eq!(note.as_deref(), Some(ALREADY_PASSED));
    }
}
