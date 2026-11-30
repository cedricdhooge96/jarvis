//! Tailscale's rules: what the engine knows of the desktop's Tailscale, and the way in a join
//! came by.
//!
//! User-flow P6 (the plan's "Interfaces of the wire"). Tailscale stays outside the engine's
//! rules: the `tailscale` CLI runs behind one seam (`engine/src/tailnet/`, Task 9), and this
//! module holds only pure rules over what that CLI printed. The types: [`TailnetFacts`] (the
//! desktop's state, its own login, whether its node is tagged, its DNS name and its own
//! addresses: a live fact, never stored, D9), [`TailnetState`], the [`Channel`] a connection
//! came on (D1, D2, D17), why a join does not pair by itself ([`JoinRefusal`], D3), the target
//! Jarvis serves ([`ServeTarget`]) and the handler found at path `/` of port 443 ([`Handler`],
//! D8). The rules: [`parse_status`] reads `tailscale status --json` (T2);
//! [`may_pair_by_itself`] is D3's one check of a join, [`may_read_for_a_join`] its first checks
//! (no `tailscale status` runs past a refusal there) and [`peer_is_tailscale`] D1's peer rule; [`serve_on_argv`] and
//! [`serve_off_argv`] are the only `serve` argvs Jarvis builds (path `/` of 443, never
//! `reset`); [`our_handler`] judges the handler at `/` of 443 in `serve status --json` (T6), and
//! [`judge_serve`] keeps a Funnel apart from that handler, so an off under a Funnel removes
//! only Jarvis's own.
//! The section's words (Task 9): [`failure_of`] reads what a failed call printed (T7's link,
//! T8's command), [`not_ready_line`] and [`other_handler_line`] say why a turn-on stops, and
//! [`served_url`] is the address Tailscale serves Jarvis at.
//! Samples: `fixtures/tailscale/`.

use std::net::IpAddr;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Where the desktop's Tailscale stands, as `tailscale status --json` says (T2).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
#[ts(export, rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum TailnetState {
    /// No `tailscale` program was found (D12).
    #[default]
    Missing,
    /// The program is there, and Tailscale does not run.
    Stopped,
    /// Tailscale runs and is signed out: the user signs in, at the address Tailscale printed
    /// when it gave one (D14).
    NeedsLogin {
        /// The sign-in address Tailscale printed.
        url: Option<String>,
    },
    /// Tailscale runs, signed in.
    Running,
}

/// What the engine read of the desktop's Tailscale: a live fact, read fresh at each join (D3)
/// and every 60 s while the Remote HUD is on (D9). No login is stored.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TailnetFacts {
    /// Where Tailscale stands.
    pub state: TailnetState,
    /// The desktop's own Tailscale login, when it is signed in.
    pub login: Option<String>,
    /// Whether the desktop's node is tagged: a tagged node pairs nothing by itself (D3).
    pub tagged: bool,
    /// The desktop's DNS name on the tailnet, the pair address's host (D5).
    pub dns_name: Option<String>,
    /// The desktop's own Tailscale addresses: a join from one of them pairs nothing (D3).
    pub own_ips: Vec<IpAddr>,
}

/// The way a connection came to the gateway (D1, D2, D17).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum Channel {
    /// The **Tailscale-only channel**: the Unix socket in the data folder whose peer is
    /// Tailscale's process (Mac and Linux).
    Socket,
    /// The loopback TCP listener (Windows and WSL, and the e2e harness): every device pairs
    /// with the QR code and PAIR. It is the channel too until a read of Tailscale found a
    /// program that gives the socket, and when the socket's path is too long (D1).
    #[default]
    Loopback,
}

/// Why a join does not pair by itself (D3): the join gets `4403 not by itself`, and the tab
/// shows the QR path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JoinRefusal {
    /// It came on the loopback listener, or its peer is not Tailscale's process.
    NotOnChannel,
    /// No `Tailscale-User-Login` header, or more than one.
    NoLogin,
    /// The header's login is not the desktop's own.
    OtherLogin,
    /// The desktop's node is tagged.
    Tagged,
    /// The stored switch "pair by itself" is off.
    SwitchOff,
    /// The fresh `tailscale status` read failed or timed out.
    StatusUnread,
    /// The source address is one of the desktop's own Tailscale addresses.
    FromThisDesktop,
    /// Tailscale gave no source address the engine can trust.
    NoSource,
}

/// What Jarvis's serve handler proxies to (D1, D2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServeTarget {
    /// The Tailscale-only channel's socket.
    Socket(PathBuf),
    /// The loopback gateway's port.
    Loopback(u16),
}

/// The serve handler at path `/` of port 443, as Jarvis judges it (D8).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Handler {
    /// No handler there.
    None,
    /// Jarvis's own: its target is Jarvis's channel.
    Ours,
    /// Jarvis's old one: its target is Jarvis's own loopback gateway port (the P5 section's
    /// copy line made it); on Mac and Linux a turn-on replaces it with the socket.
    OursOld,
    /// Someone else's: the turn-on stops and changes nothing.
    Other {
        /// What it proxies to, in Tailscale's words.
        target: String,
    },
}

/// The port Jarvis's handler serves on (D8).
const HTTPS_PORT: &str = "443";

/// The path Jarvis's handler serves (D8): a handler at another path is the user's.
const OUR_PATH: &str = "/";

/// [`Handler::Other`]'s target when Funnel is on for port 443: Jarvis never serves there.
pub const FUNNEL: &str = "Funnel";

/// Reads `tailscale status --json` (T2) into the desktop's facts.
///
/// The login is `User[<Self.UserID>].LoginName`, and only while Tailscale runs: a desktop that
/// is stopped or signed out has no login a join can equal (D3). `Self.DNSName` loses its last
/// dot. The own addresses are `Self.TailscaleIPs` (the top-level list is empty while stopped).
/// `BackendState` words other than `Running` and `NeedsLogin` (`Stopped`, `NoState`,
/// `Starting`, `NeedsMachineAuth`) read as [`TailnetState::Stopped`].
///
/// # Errors
///
/// The text is not JSON, has no `BackendState` word, or names an address that is not one. The
/// error never repeats the text: a status holds a login and addresses.
pub fn parse_status(json: &str) -> Result<TailnetFacts, String> {
    let status: serde_json::Value = serde_json::from_str(json)
        .map_err(|error| format!("tailscale status is not JSON: line {}", error.line()))?;
    let backend = status
        .get("BackendState")
        .and_then(serde_json::Value::as_str)
        .ok_or("tailscale status has no BackendState")?;
    let state = match backend {
        "Running" => TailnetState::Running,
        "NeedsLogin" => TailnetState::NeedsLogin {
            // Only Tailscale's own sign-in address is a link (D12, final review M3).
            url: non_empty(status.get("AuthURL"))
                .filter(|url| url.starts_with(TAILSCALE_LINK_PREFIX)),
        },
        _ => TailnetState::Stopped,
    };
    let own = status.get("Self");
    let login = if state == TailnetState::Running {
        own.and_then(|own| own.get("UserID"))
            .and_then(user_key)
            .and_then(|key| status.get("User")?.get(key)?.get("LoginName").cloned())
            .and_then(|name| non_empty(Some(&name)))
    } else {
        None
    };
    let tagged = own
        .and_then(|own| own.get("Tags"))
        .and_then(serde_json::Value::as_array)
        .is_some_and(|tags| !tags.is_empty());
    let dns_name = non_empty(own.and_then(|own| own.get("DNSName")))
        .map(|name| name.trim_end_matches('.').to_owned())
        .filter(|name| !name.is_empty());
    let own_ips = own
        .and_then(|own| own.get("TailscaleIPs"))
        .and_then(serde_json::Value::as_array)
        .map_or(Ok(Vec::new()), |ips| {
            ips.iter()
                .map(|ip| {
                    ip.as_str()
                        .and_then(|ip| ip.parse::<IpAddr>().ok())
                        .ok_or_else(|| {
                            "tailscale status names an address that is not one".to_owned()
                        })
                })
                .collect()
        })?;
    Ok(TailnetFacts {
        state,
        login,
        tagged,
        dns_name,
        own_ips,
    })
}

/// `Self.UserID` as the key of the `User` map: a number in T2, a string accepted too.
fn user_key(id: &serde_json::Value) -> Option<String> {
    match id {
        serde_json::Value::Number(number) => Some(number.to_string()),
        serde_json::Value::String(text) if !text.is_empty() => Some(text.clone()),
        _ => None,
    }
}

/// A JSON string that is not empty.
fn non_empty(value: Option<&serde_json::Value>) -> Option<String> {
    value
        .and_then(serde_json::Value::as_str)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}

/// Whether a join may go on to the fresh `tailscale status` read (D3: the read runs "only after
/// the channel, peer and header checks passed"): the first checks of [`may_pair_by_itself`],
/// which need no fact of Tailscale's. A join refused here runs no `tailscale` call.
///
/// # Errors
///
/// The first condition the join fails, as its [`JoinRefusal`].
pub fn may_read_for_a_join(
    channel: Channel,
    peer_is_tailscale: bool,
    header_login: &[&str],
    switch_on: bool,
) -> Result<(), JoinRefusal> {
    if channel != Channel::Socket || !peer_is_tailscale {
        return Err(JoinRefusal::NotOnChannel);
    }
    if header_login.len() != 1 {
        return Err(JoinRefusal::NoLogin);
    }
    if !switch_on {
        return Err(JoinRefusal::SwitchOff);
    }
    Ok(())
}

/// Whether the peer of a connection on the Tailscale-only channel is Tailscale's process (D1):
/// root (`0`) while the engine itself is not root, or, under `--dev` only, the one pid
/// `--tailscale-peer-pid` names (the fake's proxy). A peer of the engine's own uid is any other
/// program of the user's (a Worker among them), and pairs nothing by itself.
#[must_use]
pub fn peer_is_tailscale(
    peer_uid: u32,
    own_uid: Option<u32>,
    process_id: Option<i32>,
    named_pid: Option<i32>,
) -> bool {
    let named = process_id.is_some() && process_id == named_pid;
    let root = peer_uid == 0 && own_uid.is_some_and(|own| own != 0);
    named || root
}

/// Whether a join pairs by itself (D3), over the facts of a fresh `tailscale status` read.
///
/// The checks run in D3's order: the channel and its peer (on loopback nothing else is read,
/// so a `Tailscale-*` header there neither admits nor refuses), exactly one
/// `Tailscale-User-Login`, the stored switch, the login equal to the desktop's own (exact, and
/// none while Tailscale does not run), the node not tagged, then a trusted source address that
/// is not the desktop's own (nor a loopback address). A status that names no own address is
/// [`JoinRefusal::StatusUnread`], as a failed status read is (the caller's).
///
/// # Errors
///
/// The first condition the join fails, as its [`JoinRefusal`].
pub fn may_pair_by_itself(
    facts: &TailnetFacts,
    channel: Channel,
    peer_is_tailscale: bool,
    header_login: &[&str],
    source: Option<IpAddr>,
    switch_on: bool,
) -> Result<(), JoinRefusal> {
    may_read_for_a_join(channel, peer_is_tailscale, header_login, switch_on)?;
    let [login] = header_login else {
        return Err(JoinRefusal::NoLogin);
    };
    if facts.state != TailnetState::Running || facts.login.as_deref() != Some(*login) {
        return Err(JoinRefusal::OtherLogin);
    }
    if facts.tagged {
        return Err(JoinRefusal::Tagged);
    }
    // A status that names no own address cannot tell a join from this desktop: it is unread.
    if facts.own_ips.is_empty() {
        return Err(JoinRefusal::StatusUnread);
    }
    let source = source.ok_or(JoinRefusal::NoSource)?.to_canonical();
    if source.is_loopback() || facts.own_ips.iter().any(|ip| ip.to_canonical() == source) {
        return Err(JoinRefusal::FromThisDesktop);
    }
    Ok(())
}

/// The argv (after the program) that serves Jarvis's target at `/` of port 443 (T3, D8).
#[must_use]
pub fn serve_on_argv(target: &ServeTarget) -> Vec<String> {
    let target = match target {
        ServeTarget::Socket(path) => format!("unix:{}", path.display()),
        ServeTarget::Loopback(port) => format!("http://127.0.0.1:{port}"),
    };
    vec![
        "serve".to_owned(),
        "--bg".to_owned(),
        format!("--https={HTTPS_PORT}"),
        target,
    ]
}

/// The argv (after the program) that removes Jarvis's handler only: path `/` of port 443, so
/// a handler of the user's at another path of 443 stays (D8). Never `serve reset`.
#[must_use]
pub fn serve_off_argv() -> Vec<String> {
    vec![
        "serve".to_owned(),
        format!("--https={HTTPS_PORT}"),
        format!("--set-path={OUR_PATH}"),
        "off".to_owned(),
    ]
}

/// Judges the handler at path `/` of port 443 in `tailscale serve status --json` (T6, D8).
///
/// Its target is compared as a target, not as text: `unix:<path>` is a socket, and
/// `http://127.0.0.1:<p>`, `http://localhost:<p>`, `127.0.0.1:<p>`, `localhost:<p>` and a bare
/// `<p>` are the same loopback port. The handler is [`Handler::Ours`] when its target is
/// `target`, [`Handler::OursOld`] when `target` is a socket and the handler proxies to
/// `gateway_port`, Jarvis's own loopback gateway (the P5 section's copy line made it), and
/// [`Handler::Other`] for anything else at `/` of 443: another proxy, files, text, or a raw
/// TCP forward on 443. Funnel on for any host's 443 is `Other` with the target [`FUNNEL`],
/// whatever the handlers are: Jarvis is never served to the internet. A foreground `serve`'s
/// config (`Foreground.<session>`) is read with the same rules. A handler at another path or
/// port is no conflict.
///
/// # Errors
///
/// The text is not JSON. The error never repeats the text.
pub fn our_handler(
    serve_status_json: &str,
    target: &ServeTarget,
    gateway_port: u16,
) -> Result<Handler, String> {
    judge_serve(serve_status_json, target, gateway_port).map(ServeJudgement::handler)
}

/// What `tailscale serve status --json` holds on port 443: whether Funnel is on there, and the
/// handler at `/` judged as if no Funnel were on (final review I1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServeJudgement {
    /// Funnel is on for some host's 443.
    pub funnel: bool,
    /// The handler at `/` of 443, the Funnel not looked at.
    pub at_root: Handler,
}

impl ServeJudgement {
    /// The handler a turn-on and a read judge by: a Funnel is [`Handler::Other`] with the
    /// target [`FUNNEL`], whatever is at `/`; else the handler at `/`.
    #[must_use]
    pub fn handler(self) -> Handler {
        if self.funnel {
            Handler::Other {
                target: FUNNEL.to_owned(),
            }
        } else {
            self.at_root
        }
    }

    /// Whether Jarvis may run its off argv: the handler at `/` is Jarvis's own or its old one,
    /// under a Funnel too. The user's handler at `/` stays, Funnel or not (D8).
    #[must_use]
    pub fn ours_at_root(&self) -> bool {
        matches!(self.at_root, Handler::Ours | Handler::OursOld)
    }
}

/// [`our_handler`]'s reading with the Funnel kept apart from the handler at `/` of 443, so an
/// off under a Funnel removes only Jarvis's own handler (final review I1).
///
/// # Errors
///
/// The text is not JSON. The error never repeats the text.
pub fn judge_serve(
    serve_status_json: &str,
    target: &ServeTarget,
    gateway_port: u16,
) -> Result<ServeJudgement, String> {
    let status: serde_json::Value = serde_json::from_str(serve_status_json)
        .map_err(|error| format!("tailscale serve status is not JSON: line {}", error.line()))?;
    // The config made with `--bg`, then each one a foreground `serve` holds in its session.
    let configs: Vec<&serde_json::Value> = std::iter::once(&status)
        .chain(
            status
                .get("Foreground")
                .and_then(serde_json::Value::as_object)
                .into_iter()
                .flat_map(serde_json::Map::values),
        )
        .collect();
    let suffix = format!(":{HTTPS_PORT}");
    let on_443 = |field: &'static str| {
        configs
            .iter()
            .filter_map(move |config| config.get(field)?.as_object())
            .flatten()
            .filter(|(host_port, _)| host_port.ends_with(&suffix))
            .map(|(_, value)| value)
            .collect::<Vec<_>>()
    };
    // Funnel is per host and port: Jarvis is never served where anyone may reach it.
    let funnel = on_443("AllowFunnel")
        .into_iter()
        .any(|allowed| allowed.as_bool() == Some(true));
    let judgement = |at_root| Ok(ServeJudgement { funnel, at_root });
    if let Some(forward) = configs
        .iter()
        .find_map(|config| config.get("TCP")?.get(HTTPS_PORT)?.get("TCPForward"))
    {
        return judgement(Handler::Other {
            target: forward
                .as_str()
                .map_or_else(|| forward.to_string(), str::to_owned),
        });
    }
    let handlers = on_443("Web")
        .into_iter()
        .filter_map(|web| web.get("Handlers")?.get(OUR_PATH));
    let mut found = Handler::None;
    for handler in handlers {
        let judged = judge(handler, target, gateway_port);
        // Several hosts on 443: another's handler wins, so nothing of the user's is touched;
        // then Jarvis's old one, so a turn-on replaces it.
        found = match (found, judged) {
            (other @ Handler::Other { .. }, _) | (_, other @ Handler::Other { .. }) => other,
            (Handler::OursOld, _) | (_, Handler::OursOld) => Handler::OursOld,
            (_, judged) => judged,
        };
    }
    judgement(found)
}

/// One handler at `/` of 443, judged against Jarvis's target.
fn judge(handler: &serde_json::Value, target: &ServeTarget, gateway_port: u16) -> Handler {
    let Some(proxy) = handler.get("Proxy").and_then(serde_json::Value::as_str) else {
        let what = ["Path", "Text"]
            .iter()
            .find_map(|key| handler.get(*key).and_then(serde_json::Value::as_str))
            .map_or_else(|| handler.to_string(), str::to_owned);
        return Handler::Other { target: what };
    };
    match (served_target(proxy), target) {
        (Some(found), _) if &found == target => Handler::Ours,
        (Some(ServeTarget::Loopback(port)), ServeTarget::Socket(_)) if port == gateway_port => {
            Handler::OursOld
        }
        _ => Handler::Other {
            target: proxy.to_owned(),
        },
    }
}

/// A serve proxy's target in Tailscale's words, read as a [`ServeTarget`] when it is one.
fn served_target(proxy: &str) -> Option<ServeTarget> {
    if let Some(path) = proxy.strip_prefix("unix:") {
        return Some(ServeTarget::Socket(PathBuf::from(path)));
    }
    let rest = proxy.strip_prefix("http://").unwrap_or(proxy);
    let rest = rest.strip_suffix('/').unwrap_or(rest);
    let port = ["127.0.0.1:", "localhost:"]
        .iter()
        .find_map(|host| rest.strip_prefix(host))
        .unwrap_or(rest);
    port.parse::<u16>().ok().map(ServeTarget::Loopback)
}

/// Why the turn-on stopped when Funnel is on for port 443, and why Jarvis's handler went when
/// a Funnel came while it served: Jarvis is never served to the internet.
pub const FUNNEL_REASON: &str =
    "Tailscale Funnel is on for port 443. Jarvis stays off the public internet.";

/// The start of every address Tailscale prints for the user's act in the admin console or its
/// sign-in (T7): the only Tailscale address the section links to, besides the download page.
pub const TAILSCALE_LINK_PREFIX: &str = "https://login.tailscale.com/";

/// The page the section sends the user to when no `tailscale` program is found (D12).
pub const DOWNLOAD_PAGE: &str = "https://tailscale.com/download";

/// The command the section shows to copy when Linux refuses `serve` to the user (T8, D14):
/// Jarvis runs no `sudo`.
pub const OPERATOR_COMMAND: &str = "sudo tailscale set --operator=$USER";

/// Why a `tailscale` call failed, in the words the section shows (D14).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallFailure {
    /// Tailscale's own first line, or the engine's.
    pub reason: String,
    /// The address Tailscale printed for the user's act (T7), when it printed one.
    pub link: Option<String>,
    /// The command to copy (T8), when one fixes it.
    pub command: Option<String>,
}

impl CallFailure {
    /// A failure the engine words itself, with no link and no command.
    #[must_use]
    pub fn said(reason: impl Into<String>) -> Self {
        Self {
            reason: reason.into(),
            link: None,
            command: None,
        }
    }
}

/// What a `tailscale` call that failed printed, on stderr or stdout (T7, T8: the real `serve`
/// prints Serve's enable link on stdout, review I1), as the section shows it: its first line that is not empty, the first address under [`TAILSCALE_LINK_PREFIX`] it
/// printed, and [`OPERATOR_COMMAND`] when it says `Access denied`. The reason is cut at 200
/// characters.
#[must_use]
pub fn failure_of(printed: &str) -> CallFailure {
    let reason = printed
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map_or_else(
            || "tailscale failed and said nothing".to_owned(),
            |line| line.chars().take(200).collect(),
        );
    let link = printed
        .split_whitespace()
        .find(|word| word.starts_with(TAILSCALE_LINK_PREFIX))
        .map(str::to_owned);
    let command = printed
        .to_ascii_lowercase()
        .contains("access denied")
        .then(|| OPERATOR_COMMAND.to_owned());
    CallFailure {
        reason,
        link,
        command,
    }
}

/// Why a turn-on cannot go on while Tailscale is not running (D14); none while it runs.
#[must_use]
pub fn not_ready_line(state: &TailnetState) -> Option<CallFailure> {
    match state {
        TailnetState::Running => None,
        TailnetState::Missing => Some(CallFailure {
            reason: "Tailscale is missing on this computer. Install Tailscale, then try again."
                .to_owned(),
            link: Some(DOWNLOAD_PAGE.to_owned()),
            command: None,
        }),
        TailnetState::Stopped => Some(CallFailure::said(
            "Tailscale is stopped. Start Tailscale, then try again.",
        )),
        TailnetState::NeedsLogin { url } => Some(CallFailure {
            reason: "Tailscale is signed out. Sign in to Tailscale, then try again.".to_owned(),
            link: url.clone(),
            command: None,
        }),
    }
}

/// D8's line when the handler at `/` of 443 is not Jarvis's: the turn-on changes nothing.
#[must_use]
pub fn other_handler_line(target: &str) -> String {
    if target == FUNNEL {
        return FUNNEL_REASON.to_owned();
    }
    format!("Tailscale already serves {target} on port 443. Jarvis changes nothing.")
}

/// The address Tailscale serves Jarvis's handler at: `https://<DNS name>/`; none while
/// Tailscale gives no DNS name.
#[must_use]
pub fn served_url(facts: &TailnetFacts) -> Option<String> {
    facts
        .dns_name
        .as_ref()
        .map(|name| format!("https://{name}/"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// T7 (assumed): Serve not enabled prints its line and the admin console's link.
    #[test]
    fn a_serve_that_is_not_enabled_gives_its_line_and_its_link() {
        let failure = failure_of(
            "Serve is not enabled on your tailnet.\nTo enable, visit:\n\n         https://login.tailscale.com/f/serve?node=nExample1\n",
        );
        assert_eq!(failure.reason, "Serve is not enabled on your tailnet.");
        assert_eq!(
            failure.link.as_deref(),
            Some("https://login.tailscale.com/f/serve?node=nExample1")
        );
        assert_eq!(failure.command, None);
    }

    /// T8 (assumed, Linux): `Access denied` gives the operator command to copy, no link.
    #[test]
    fn access_denied_gives_the_operator_command() {
        let failure = failure_of("Access denied: serve config denied\nUse 'sudo tailscale serve'");
        assert_eq!(failure.command.as_deref(), Some(OPERATOR_COMMAND));
        assert_eq!(failure.link, None);
    }

    /// A link to another site is never taken: the opener allows only Tailscale's.
    #[test]
    fn a_link_to_another_site_is_not_taken() {
        let failure = failure_of("visit https://login.example.invalid/f/serve to enable");
        assert_eq!(failure.link, None);
    }

    /// The wire's words: a union on `kind` for the state, a word for the channel.
    #[test]
    fn the_tailnet_state_and_the_channel_read_as_their_wire_words() {
        let states = [
            (TailnetState::Missing, r#"{"kind":"missing"}"#),
            (TailnetState::Stopped, r#"{"kind":"stopped"}"#),
            (
                TailnetState::NeedsLogin {
                    url: Some("https://login.example.invalid/a1".to_owned()),
                },
                r#"{"kind":"needsLogin","url":"https://login.example.invalid/a1"}"#,
            ),
            (TailnetState::Running, r#"{"kind":"running"}"#),
        ];
        for (state, text) in states {
            assert_eq!(serde_json::to_string(&state).unwrap(), text);
            assert_eq!(serde_json::from_str::<TailnetState>(text).unwrap(), state);
        }
        assert_eq!(
            serde_json::to_string(&[Channel::Socket, Channel::Loopback]).unwrap(),
            r#"["socket","loopback"]"#
        );
    }

    const RUNNING: &str = include_str!("../../../fixtures/tailscale/status-running.json");
    const STOPPED: &str = include_str!("../../../fixtures/tailscale/status-stopped.json");
    const NEEDS_LOGIN: &str = include_str!("../../../fixtures/tailscale/status-needs-login.json");
    const TAGGED: &str = include_str!("../../../fixtures/tailscale/status-tagged.json");
    const SERVE_EMPTY: &str = include_str!("../../../fixtures/tailscale/serve-status-empty.json");
    const SERVE_OURS: &str = include_str!("../../../fixtures/tailscale/serve-status-ours.json");
    const SERVE_OTHER: &str = include_str!("../../../fixtures/tailscale/serve-status-other.json");
    const SERVE_FUNNEL: &str = include_str!("../../../fixtures/tailscale/serve-status-funnel.json");

    const LOGIN: &str = "user@example.invalid";
    const GATEWAY_PORT: u16 = 8787;

    fn socket() -> ServeTarget {
        ServeTarget::Socket(PathBuf::from(
            "/home/user/.local/share/jarvis/remote/gateway.sock",
        ))
    }

    /// A serve status with one handler at path `/` of port 443.
    fn serve_at_root(proxy: &str) -> String {
        serde_json::json!({
            "TCP": {"443": {"HTTPS": true}},
            "Web": {"desk.tail-example.invalid:443": {"Handlers": {"/": {"Proxy": proxy}}}}
        })
        .to_string()
    }

    fn ip(text: &str) -> IpAddr {
        text.parse().unwrap()
    }

    /// The desktop as `status-running.json` reads: running, signed in, untagged.
    fn running() -> TailnetFacts {
        parse_status(RUNNING).unwrap()
    }

    /// A join that meets every condition of D3: each refusal test changes one input.
    fn join(facts: &TailnetFacts) -> Result<(), JoinRefusal> {
        may_pair_by_itself(
            facts,
            Channel::Socket,
            true,
            &[LOGIN],
            Some(ip("100.64.0.2")),
            true,
        )
    }

    #[test]
    fn parse_status_reads_the_desktops_own_login() {
        let facts = running();
        assert_eq!(facts.state, TailnetState::Running);
        assert_eq!(facts.login.as_deref(), Some(LOGIN));
        assert!(!facts.tagged);
        assert_eq!(facts.dns_name.as_deref(), Some("desk.tail-example.invalid"));
        assert_eq!(
            facts.own_ips,
            vec![ip("100.64.0.1"), ip("fd7a:115c:a1e0::1")]
        );

        // The login is the one of `Self.UserID`, not the first user nor the tailnet's name.
        let two_users = serde_json::json!({
            "BackendState": "Running",
            "Self": {"UserID": 1002, "DNSName": "desk.tail-example.invalid.",
                     "TailscaleIPs": ["100.64.0.1"]},
            "CurrentTailnet": {"Name": "team.example.invalid"},
            "User": {
                "1001": {"ID": 1001, "LoginName": "other@example.invalid"},
                "1002": {"ID": 1002, "LoginName": "owner@example.invalid"}
            }
        })
        .to_string();
        assert_eq!(
            parse_status(&two_users).unwrap().login.as_deref(),
            Some("owner@example.invalid")
        );
    }

    #[test]
    fn parse_status_reads_a_tagged_node() {
        let facts = parse_status(TAGGED).unwrap();
        assert_eq!(facts.state, TailnetState::Running);
        assert!(facts.tagged);
        assert!(!running().tagged);
    }

    #[test]
    fn parse_status_reads_stopped_and_needs_login() {
        let stopped = parse_status(STOPPED).unwrap();
        assert_eq!(stopped.state, TailnetState::Stopped);
        assert_eq!(stopped.login, None);
        // The top-level list is empty while stopped; `Self`'s still names the desktop.
        assert_eq!(stopped.own_ips.len(), 2);

        let needs_login = parse_status(NEEDS_LOGIN).unwrap();
        assert_eq!(
            needs_login.state,
            TailnetState::NeedsLogin {
                url: Some("https://login.tailscale.com/a/example".to_owned())
            }
        );
        assert_eq!(needs_login.login, None);
        // Final review M3: a sign-in address that is not Tailscale's own is never taken.
        let mut elsewhere: serde_json::Value = serde_json::from_str(NEEDS_LOGIN).unwrap();
        elsewhere["AuthURL"] = serde_json::json!("https://example.invalid/a/example");
        assert_eq!(
            parse_status(&elsewhere.to_string()).unwrap().state,
            TailnetState::NeedsLogin { url: None }
        );

        for (word, state) in [
            ("NoState", TailnetState::Stopped),
            ("Starting", TailnetState::Stopped),
            ("NeedsMachineAuth", TailnetState::Stopped),
            ("NeedsLogin", TailnetState::NeedsLogin { url: None }),
        ] {
            let text = serde_json::json!({"BackendState": word, "AuthURL": ""}).to_string();
            let facts = parse_status(&text).unwrap();
            assert_eq!(facts.state, state, "{word}");
            assert_eq!(facts.login, None, "{word}");
        }
    }

    #[test]
    fn a_status_that_is_not_json_is_an_error() {
        assert!(parse_status("tailscale: not running").is_err());
        assert!(parse_status("").is_err());
        assert!(parse_status("{}").is_err(), "no BackendState");
        // The error never repeats the text it read: a status holds a login.
        let error =
            parse_status(r#"{"BackendState": 1, "x": "user@example.invalid"}"#).unwrap_err();
        assert!(!error.contains("example.invalid"), "{error}");
        let error = parse_status(
            r#"{"BackendState": "Running", "Self": {"TailscaleIPs": ["user@example.invalid"]}}"#,
        )
        .unwrap_err();
        assert!(!error.contains("example.invalid"), "{error}");
    }

    #[test]
    fn the_socket_target_argv_is_t3s() {
        assert_eq!(
            serve_on_argv(&socket()),
            [
                "serve",
                "--bg",
                "--https=443",
                "unix:/home/user/.local/share/jarvis/remote/gateway.sock"
            ]
        );
    }

    #[test]
    fn the_loopback_target_argv_is_t3s() {
        assert_eq!(
            serve_on_argv(&ServeTarget::Loopback(GATEWAY_PORT)),
            ["serve", "--bg", "--https=443", "http://127.0.0.1:8787"]
        );
        assert_eq!(
            serve_off_argv(),
            ["serve", "--https=443", "--set-path=/", "off"]
        );
    }

    #[test]
    fn no_argv_jarvis_builds_resets_serve() {
        let argvs = [
            serve_on_argv(&socket()),
            serve_on_argv(&ServeTarget::Loopback(GATEWAY_PORT)),
            serve_off_argv(),
        ];
        for argv in argvs {
            assert_eq!(argv.first().map(String::as_str), Some("serve"));
            for word in ["reset", "up", "login", "set", "cert", "funnel"] {
                assert!(!argv.iter().any(|a| a == word), "{argv:?} holds {word}");
            }
        }
    }

    #[test]
    fn our_handler_finds_jarvis_by_its_target() {
        assert_eq!(
            our_handler(SERVE_OURS, &socket(), GATEWAY_PORT),
            Ok(Handler::Ours)
        );
        assert_eq!(
            our_handler(SERVE_EMPTY, &socket(), GATEWAY_PORT),
            Ok(Handler::None)
        );
        let loopback = ServeTarget::Loopback(GATEWAY_PORT);
        for spelling in [
            "http://127.0.0.1:8787",
            "http://localhost:8787",
            "http://127.0.0.1:8787/",
            "127.0.0.1:8787",
            "localhost:8787",
            "8787",
        ] {
            assert_eq!(
                our_handler(&serve_at_root(spelling), &loopback, GATEWAY_PORT),
                Ok(Handler::Ours),
                "{spelling}"
            );
        }
        assert!(our_handler("not json", &socket(), GATEWAY_PORT).is_err());
    }

    #[test]
    fn another_handler_on_443_is_other_with_its_target() {
        let other = Handler::Other {
            target: "http://127.0.0.1:3000".to_owned(),
        };
        // A loopback handler on a port that is not the gateway's is the user's own.
        assert_eq!(
            our_handler(SERVE_OTHER, &socket(), GATEWAY_PORT),
            Ok(other.clone())
        );
        assert_eq!(
            our_handler(
                SERVE_OTHER,
                &ServeTarget::Loopback(GATEWAY_PORT),
                GATEWAY_PORT
            ),
            Ok(other)
        );
        // Another socket is not Jarvis's channel.
        assert_eq!(
            our_handler(
                &serve_at_root("unix:/run/other.sock"),
                &socket(),
                GATEWAY_PORT
            ),
            Ok(Handler::Other {
                target: "unix:/run/other.sock".to_owned()
            })
        );
        // A handler at `/` that serves files, not a proxy, is still someone else's.
        let files = serde_json::json!({
            "Web": {"desk.tail-example.invalid:443": {"Handlers": {"/": {"Path": "/srv/www"}}}}
        })
        .to_string();
        assert_eq!(
            our_handler(&files, &socket(), GATEWAY_PORT),
            Ok(Handler::Other {
                target: "/srv/www".to_owned()
            })
        );
        // A raw TCP forward on 443 holds the port too.
        let forward =
            serde_json::json!({"TCP": {"443": {"TCPForward": "127.0.0.1:22"}}}).to_string();
        assert_eq!(
            our_handler(&forward, &socket(), GATEWAY_PORT),
            Ok(Handler::Other {
                target: "127.0.0.1:22".to_owned()
            })
        );
    }

    #[test]
    fn a_handler_at_another_path_is_not_a_conflict() {
        let grafana = serde_json::json!({
            "TCP": {"443": {"HTTPS": true}},
            "Web": {"desk.tail-example.invalid:443": {"Handlers": {
                "/grafana": {"Proxy": "http://127.0.0.1:3001"}
            }}}
        })
        .to_string();
        assert_eq!(
            our_handler(&grafana, &socket(), GATEWAY_PORT),
            Ok(Handler::None)
        );
        // A handler at `/` of another port is not a conflict either.
        let other_port = serde_json::json!({
            "TCP": {"8443": {"HTTPS": true}},
            "Web": {"desk.tail-example.invalid:8443": {"Handlers": {
                "/": {"Proxy": "http://127.0.0.1:3000"}
            }}}
        })
        .to_string();
        assert_eq!(
            our_handler(&other_port, &socket(), GATEWAY_PORT),
            Ok(Handler::None)
        );
    }

    #[test]
    fn a_funnel_on_443_is_other() {
        let funnel = Handler::Other {
            target: "Funnel".to_owned(),
        };
        // Funnel is per host and port: a handler at `/blog` alone still opens 443 to anyone.
        assert_eq!(
            our_handler(SERVE_FUNNEL, &socket(), GATEWAY_PORT),
            Ok(funnel.clone())
        );
        // Jarvis's own handler under Funnel is never kept.
        let mut ours: serde_json::Value = serde_json::from_str(SERVE_OURS).unwrap();
        ours["AllowFunnel"] = serde_json::json!({"desk.tail-example.invalid:443": true});
        assert_eq!(
            our_handler(&ours.to_string(), &socket(), GATEWAY_PORT),
            Ok(funnel)
        );
        // Funnel off on 443, or on another port only, is no conflict.
        for allow in [
            serde_json::json!({"desk.tail-example.invalid:443": false}),
            serde_json::json!({"desk.tail-example.invalid:8443": true}),
        ] {
            ours["AllowFunnel"] = allow;
            assert_eq!(
                our_handler(&ours.to_string(), &socket(), GATEWAY_PORT),
                Ok(Handler::Ours)
            );
        }
    }

    /// Final review I1: under a Funnel the handler at `/` is still judged, so an off removes
    /// only Jarvis's own handler, never the user's.
    #[test]
    fn under_a_funnel_the_handler_at_root_is_still_judged() {
        let funnel_over = |proxy: &str| {
            let mut status: serde_json::Value =
                serde_json::from_str(&serve_at_root(proxy)).unwrap();
            status["AllowFunnel"] = serde_json::json!({"desk.tail-example.invalid:443": true});
            judge_serve(&status.to_string(), &socket(), GATEWAY_PORT).unwrap()
        };
        let users = funnel_over("http://127.0.0.1:3000");
        assert!(users.funnel);
        assert!(!users.ours_at_root(), "{users:?}");
        let ours = funnel_over("unix:/home/user/.local/share/jarvis/remote/gateway.sock");
        assert_eq!(ours.at_root, Handler::Ours);
        assert!(ours.ours_at_root());
        let old = funnel_over(&format!("http://127.0.0.1:{GATEWAY_PORT}"));
        assert_eq!(old.at_root, Handler::OursOld);
        assert!(old.ours_at_root());
        // A Funnel with nothing at `/` (the fixture's handler is at `/blog`): nothing to remove.
        let judged = judge_serve(SERVE_FUNNEL, &socket(), GATEWAY_PORT).unwrap();
        assert!(judged.funnel);
        assert_eq!(judged.at_root, Handler::None);
    }

    #[test]
    fn a_foreground_serve_on_443_is_other() {
        let foreground = serde_json::json!({
            "Foreground": {"session-1": {
                "TCP": {"443": {"HTTPS": true}},
                "Web": {"desk.tail-example.invalid:443": {"Handlers": {
                    "/": {"Proxy": "http://127.0.0.1:3000"}
                }}}
            }}
        })
        .to_string();
        assert_eq!(
            our_handler(&foreground, &socket(), GATEWAY_PORT),
            Ok(Handler::Other {
                target: "http://127.0.0.1:3000".to_owned()
            })
        );
        let funnel = serde_json::json!({
            "Foreground": {"session-1": {"AllowFunnel": {"desk.tail-example.invalid:443": true}}}
        })
        .to_string();
        assert_eq!(
            our_handler(&funnel, &socket(), GATEWAY_PORT),
            Ok(Handler::Other {
                target: "Funnel".to_owned()
            })
        );
    }

    #[test]
    fn two_hosts_with_ours_and_ours_old_give_ours_old() {
        // Both are Jarvis's; the old one wins, so a turn-on replaces it with the socket.
        let mixed = serde_json::json!({
            "Web": {
                "desk.tail-example.invalid:443": {"Handlers": {"/": {
                    "Proxy": "unix:/home/user/.local/share/jarvis/remote/gateway.sock"
                }}},
                "desk-2.tail-example.invalid:443": {"Handlers": {"/": {
                    "Proxy": "http://127.0.0.1:8787"
                }}}
            }
        })
        .to_string();
        assert_eq!(
            our_handler(&mixed, &socket(), GATEWAY_PORT),
            Ok(Handler::OursOld)
        );
    }

    #[test]
    fn the_old_loopback_handler_is_ours_old() {
        for spelling in ["http://127.0.0.1:8787", "8787"] {
            assert_eq!(
                our_handler(&serve_at_root(spelling), &socket(), GATEWAY_PORT),
                Ok(Handler::OursOld),
                "{spelling}"
            );
        }
        // Another loopback port is the user's own, never Jarvis's old one.
        assert_eq!(
            our_handler(
                &serve_at_root("http://127.0.0.1:8788"),
                &socket(),
                GATEWAY_PORT
            ),
            Ok(Handler::Other {
                target: "http://127.0.0.1:8788".to_owned()
            })
        );
    }

    #[test]
    fn a_join_with_the_same_login_on_the_channel_pairs() {
        assert_eq!(join(&running()), Ok(()));
    }

    /// D3: the channel, the peer, one login header and the switch are judged before any
    /// `tailscale status` runs.
    #[test]
    fn a_join_reads_status_only_past_the_channel_peer_header_and_switch() {
        assert_eq!(
            may_read_for_a_join(Channel::Socket, true, &[LOGIN], true),
            Ok(())
        );
        assert_eq!(
            may_read_for_a_join(Channel::Loopback, true, &[LOGIN], true),
            Err(JoinRefusal::NotOnChannel)
        );
        assert_eq!(
            may_read_for_a_join(Channel::Socket, false, &[LOGIN], true),
            Err(JoinRefusal::NotOnChannel)
        );
        assert_eq!(
            may_read_for_a_join(Channel::Socket, true, &[], true),
            Err(JoinRefusal::NoLogin)
        );
        assert_eq!(
            may_read_for_a_join(Channel::Socket, true, &[LOGIN, LOGIN], true),
            Err(JoinRefusal::NoLogin)
        );
        assert_eq!(
            may_read_for_a_join(Channel::Socket, true, &[LOGIN], false),
            Err(JoinRefusal::SwitchOff)
        );
    }

    /// D1: root while the engine is not root, or the pid `--tailscale-peer-pid` names; never a
    /// process of the engine's own uid.
    #[test]
    fn the_peer_is_tailscale_when_root_or_the_named_pid() {
        assert!(peer_is_tailscale(0, Some(1000), Some(77), None));
        assert!(
            !peer_is_tailscale(1000, Some(1000), Some(77), None),
            "same uid"
        );
        assert!(
            !peer_is_tailscale(0, Some(0), Some(77), None),
            "an engine that runs as root cannot tell Tailscale by its uid"
        );
        assert!(
            !peer_is_tailscale(0, None, Some(77), None),
            "own uid unknown"
        );
        assert!(
            !peer_is_tailscale(1001, Some(1000), Some(77), None),
            "another user"
        );
        assert!(peer_is_tailscale(1000, Some(1000), Some(77), Some(77)));
        assert!(!peer_is_tailscale(1000, Some(1000), Some(78), Some(77)));
        assert!(!peer_is_tailscale(1000, Some(1000), None, Some(77)));
    }

    #[test]
    fn a_join_on_loopback_never_pairs_by_itself() {
        let facts = running();
        let refusal = may_pair_by_itself(
            &facts,
            Channel::Loopback,
            true,
            &[LOGIN],
            Some(ip("100.64.0.2")),
            true,
        );
        assert_eq!(refusal, Err(JoinRefusal::NotOnChannel));
        // On loopback the headers are not read: no header gives the same answer.
        assert_eq!(
            may_pair_by_itself(&facts, Channel::Loopback, true, &[], None, false),
            Err(JoinRefusal::NotOnChannel)
        );
    }

    #[test]
    fn a_join_from_a_peer_that_is_not_tailscale_pairs_nothing() {
        let refusal = may_pair_by_itself(
            &running(),
            Channel::Socket,
            false,
            &[LOGIN],
            Some(ip("100.64.0.2")),
            true,
        );
        assert_eq!(refusal, Err(JoinRefusal::NotOnChannel));
    }

    #[test]
    fn a_join_with_another_login_pairs_nothing() {
        let facts = running();
        for login in ["other@example.invalid", "", "USER@example.invalid"] {
            let refusal = may_pair_by_itself(
                &facts,
                Channel::Socket,
                true,
                &[login],
                Some(ip("100.64.0.2")),
                true,
            );
            assert_eq!(refusal, Err(JoinRefusal::OtherLogin), "{login}");
        }
        // A desktop that is not signed in and running has no login a header can equal.
        for status in [STOPPED, NEEDS_LOGIN] {
            assert_eq!(
                join(&parse_status(status).unwrap()),
                Err(JoinRefusal::OtherLogin)
            );
        }
    }

    #[test]
    fn a_join_with_two_login_headers_pairs_nothing() {
        let facts = running();
        for headers in [&[LOGIN, LOGIN][..], &[][..]] {
            let refusal = may_pair_by_itself(
                &facts,
                Channel::Socket,
                true,
                headers,
                Some(ip("100.64.0.2")),
                true,
            );
            assert_eq!(refusal, Err(JoinRefusal::NoLogin), "{headers:?}");
        }
    }

    #[test]
    fn a_join_on_a_tagged_desktop_pairs_nothing() {
        assert_eq!(
            join(&parse_status(TAGGED).unwrap()),
            Err(JoinRefusal::Tagged)
        );
    }

    #[test]
    fn a_join_with_the_switch_off_pairs_nothing() {
        let refusal = may_pair_by_itself(
            &running(),
            Channel::Socket,
            true,
            &[LOGIN],
            Some(ip("100.64.0.2")),
            false,
        );
        assert_eq!(refusal, Err(JoinRefusal::SwitchOff));
    }

    #[test]
    fn a_join_from_the_desktops_own_address_pairs_nothing() {
        let facts = running();
        for source in [
            "100.64.0.1",
            "fd7a:115c:a1e0::1",
            "::ffff:100.64.0.1",
            "127.0.0.1",
            "::1",
        ] {
            let refusal = may_pair_by_itself(
                &facts,
                Channel::Socket,
                true,
                &[LOGIN],
                Some(ip(source)),
                true,
            );
            assert_eq!(refusal, Err(JoinRefusal::FromThisDesktop), "{source}");
        }
    }

    #[test]
    fn a_join_when_the_desktop_does_not_run_or_names_no_address_pairs_nothing() {
        // The right login on a desktop that is not running still pairs nothing.
        let stopped = TailnetFacts {
            state: TailnetState::Stopped,
            ..running()
        };
        assert_eq!(join(&stopped), Err(JoinRefusal::OtherLogin));
        // A status with no own address cannot refuse a join from this desktop: it is unread.
        let no_ips = TailnetFacts {
            own_ips: Vec::new(),
            ..running()
        };
        assert_eq!(join(&no_ips), Err(JoinRefusal::StatusUnread));
    }

    #[test]
    fn a_join_with_no_source_address_pairs_nothing() {
        let refusal = may_pair_by_itself(&running(), Channel::Socket, true, &[LOGIN], None, true);
        assert_eq!(refusal, Err(JoinRefusal::NoSource));
    }
}
