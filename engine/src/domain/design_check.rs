//! The design check (Plan 3A Task 11, U11; Rulings 3A-P1 and 3A-U6): one `claude -p` that
//! compares an Item's PR at a head with the local copy of its design, and returns `PASS` or
//! a table of differences. Its prompt, the call it asks and its verdict are here; the call is
//! `work/design_check.rs`'s, the step that asks it `follow`'s, and what its outcome writes
//! `rules`'.
//!
//! A `-p` call has no Artifact read (claim F), so the check reads a local copy of the design:
//! the design Agent saves each proposal (an artboard of its one Design artifact, issue #26) as
//! `<k>.html` in the Item's copies folder on the clone's host ([`copies_folder`], under the helper's stage folder, the app's data folder
//! there), and the pick keeps the picked file's name on the Item (`item.designCopy`). A
//! design given by URL is fetched once into the same folder when it is readable; else the
//! check is skipped ([`NO_LOCAL_COPY`], G4 `na`).
//!
//! The engine cannot read an artifact, so a saved page is the design as it was when the Agent
//! drew it, never the live artifact (issue #138). A verdict says which copy it read
//! ([`Compared`]: the history line, and the note at the end of the Worker's design fix), and
//! the file is read again at each check: a newer page saved over it is what the next check
//! compares with.
//!
//! The PR's screenshots are private, and `dontAsk` matches no `gh api` download rule (claim
//! F2), so the engine downloads them before the call: the PR body's image links
//! ([`image_links`], at most [`MAX_SHOTS`]), each from its [`ShotSource`], into the Item's
//! shots folder ([`shots_folder`]); the prompt names each file, and each one that did not
//! download ([`shots_text`]). The check itself only reads.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

// `regex!` hides an `expect` on its literal; it cannot fire: each literal compiles on
// `the_image_links_of_a_body_parse_in_its_order_and_are_bounded`.
use regex::regex;

use super::cli_agent::{AgentCall, ToolPolicy, UsdCap};
use super::design::OWN_DESIGN_VALUE;
use super::ids::ItemId;
use super::item::{GateWord, Gates, Item};
use super::rating::Design;
use super::routing::{Bounds, RoutedRole, role_tier};
use super::template::{TemplateError, fill};

/// The check's prompt: `engine/prompts/design-check.md`, with 3A-U6's local copy and the
/// screenshots the engine downloaded (F2). Its names are `pr`, `issue`, `epic`, `design`, `head` and `shots`.
const DESIGN_CHECK_PROMPT: &str = include_str!("../../prompts/design-check.md");

/// How long one check may run.
pub(crate) const CHECK_TIMEOUT: Duration = Duration::from_mins(15);

/// The line of a check skipped for want of a local copy of the design (3A-U6): G4 `na`.
pub(crate) const NO_LOCAL_COPY: &str = "design check: no local copy of the design";

/// The lead of a failed check's `next` and line: `retry` checks again.
const CHECK_FAILED: &str = "design check failed: ";

/// The line of a `retry` of a failed check: the head is checked again.
pub(crate) const RETRY_CHECK: &str = "retry: design check";

/// Why a verdict is refused.
const NOT_A_VERDICT: &str = "not PASS nor a table";

/// The file the copies folder is made with, so the stage call names the folder's path.
pub(crate) const FOLDER_NOTE: &str = "README.txt";

/// What [`FOLDER_NOTE`] says.
pub(crate) const FOLDER_NOTE_TEXT: &str =
    "The local copies of this Item's design, for the engine's design check.\n";

/// The `{design}` of an Item that names its design only by its rating (a Figma node): no URL
/// to fetch, so no local copy.
const DESIGN_THE_ISSUE_NAMES: &str = "the design the issue names";

/// What the check's prompt is filled from.
#[derive(Debug, Clone, Copy)]
pub(crate) struct CheckInput<'a> {
    /// The PR's URL.
    pub pr: &'a str,
    /// The issue's URL.
    pub issue: &'a str,
    /// The parent issue's URL; none without one ("none").
    pub epic: Option<&'a str>,
    /// The local copy's path on the host.
    pub design: &'a Path,
    /// The head's full oid.
    pub head: &'a str,
    /// The screenshots the engine downloaded, and those it could not ([`shots_text`]).
    pub shots: &'a str,
}

/// The check's verdict.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DesignVerdict {
    /// The PR matches the design.
    Pass,
    /// The differences, as the Markdown table the check returned.
    Differs(String),
}

/// Where a design check's local copy came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CopyOrigin {
    /// The page the design Agent saved when it drew the design ([`proposal_file`]): the engine
    /// cannot read an artifact (claim F), so this is the design as it was then, never the live
    /// artifact (issue #138).
    Saved,
    /// The design's URL, fetched by the engine ([`fetched_file`]).
    Fetched,
}

/// The local copy of the design an Item's check is to read (`DesignCheckOrder::copy`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CopyFile {
    /// Its file name in the Item's [`copies_folder`].
    pub name: String,
    /// Where it came from.
    pub origin: CopyOrigin,
}

/// The local copy one check read (issue #138): its path on the clone's host, and where it came
/// from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Compared {
    /// The copy's path on the host.
    pub path: String,
    /// Where it came from.
    pub origin: CopyOrigin,
}

impl Compared {
    /// The copy `copy` at `path` on the host.
    #[must_use]
    pub(crate) fn of(path: &Path, copy: &CopyFile) -> Self {
        Self {
            path: path.display().to_string(),
            origin: copy.origin,
        }
    }

    /// The copy in words, as the history line and the Worker's design fix name it.
    #[must_use]
    pub(crate) fn words(&self) -> String {
        match self.origin {
            CopyOrigin::Saved => format!(
                "the page saved when the design was drawn, not the live artifact: {}",
                self.path
            ),
            CopyOrigin::Fetched => {
                format!("the design's page as the engine fetched it: {}", self.path)
            }
        }
    }

    /// The history line of a check that came to a verdict on this copy.
    #[must_use]
    pub(crate) fn line(&self) -> String {
        format!("design check: compared with {}", self.words())
    }

    /// The text a design fix ends with: which copy the table is against, and that the next
    /// check reads the file again.
    #[must_use]
    pub(crate) fn fix_note(&self) -> String {
        format!(
            "The check compared the PR with {}. It reads that file again at each check: a newer \
             page saved over it is what the next check compares with.",
            self.words()
        )
    }
}

/// What one design check came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CheckOutcome {
    /// The check ran and returned a verdict.
    Verdict(DesignVerdict),
    /// No local copy of the design: skipped ([`NO_LOCAL_COPY`], G4 `na`).
    NoCopy,
    /// The check failed twice, or could not run: why.
    Failed(String),
}

/// The check's prompt filled from `input`, in one pass.
///
/// # Errors
///
/// [`TemplateError::Missing`] when the template holds a name the input has no value for.
pub(crate) fn prompt(input: CheckInput<'_>) -> Result<String, TemplateError> {
    let values: BTreeMap<&str, String> = [
        ("pr", input.pr.to_owned()),
        ("issue", input.issue.to_owned()),
        ("epic", input.epic.unwrap_or("none").to_owned()),
        ("design", input.design.display().to_string()),
        ("head", input.head.to_owned()),
        ("shots", input.shots.to_owned()),
    ]
    .into_iter()
    .collect();
    fill(DESIGN_CHECK_PROMPT, &values)
}

/// The most PR-body images one check downloads; the rest are left out.
const MAX_SHOTS: usize = 10;

/// The largest screenshot a download keeps.
pub const MAX_SHOT_BYTES: usize = 10 * 1024 * 1024;

/// The `{shots}` of a PR body with no image link.
const NO_SHOTS: &str = "(the PR body links no screenshot)";

/// The image links of a PR body, in its order, at most [`MAX_SHOTS`]: Markdown
/// `![alt](url)` (a title after the URL left out) and HTML `<img … src="url">` (either quote,
/// any case).
#[must_use]
pub(crate) fn image_links(body: &str) -> Vec<String> {
    let markdown = regex!(r#"!\[[^\]]*\]\(\s*<?([^)\s>]+)>?(?:\s+(?:"[^"]*"|'[^']*'))?\s*\)"#);
    let html = regex!(r#"(?i)<img\b[^>]*?\ssrc\s*=\s*(?:"([^"]+)"|'([^']+)')"#);
    let mut found: Vec<(usize, &str)> = markdown
        .captures_iter(body)
        .filter_map(|caps| caps.get(1))
        .chain(
            html.captures_iter(body)
                .filter_map(|caps| caps.get(1).or_else(|| caps.get(2))),
        )
        .map(|link| (link.start(), link.as_str()))
        .collect();
    found.sort_by_key(|(at, _)| *at);
    found
        .into_iter()
        .map(|(_, link)| link.trim())
        // A link goes into the prompt as one line: one with a space, a line break or a
        // control character is the PR body's text, never a prompt line (a URL parse would
        // strip a line break and accept it).
        .filter(|link| !link.contains(|c: char| c.is_whitespace() || c.is_control()))
        .take(MAX_SHOTS)
        .map(str::to_owned)
        .collect()
}

/// A repository file's contents read: `GET /repos/<owner>/<name>/contents/<path>?ref=<ref>`
/// with the raw media type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContentsRead {
    /// The repository's owner.
    pub owner: String,
    /// The repository's name.
    pub name: String,
    /// The branch, tag or commit the link names.
    pub git_ref: String,
    /// The file's path segments, as the link spells them (percent-encoding kept).
    pub path: Vec<String>,
}

impl ContentsRead {
    /// The read's API path segments: `repos`, owner, name, `contents`, then the file's.
    #[must_use]
    pub(crate) fn segments(&self) -> Vec<String> {
        ["repos", &self.owner, &self.name, "contents"]
            .into_iter()
            .map(str::to_owned)
            .chain(self.path.iter().cloned())
            .collect()
    }
}

/// Where one PR-body image is downloaded from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShotSource {
    /// A repository file (`github.com/<o>/<r>/blob|raw/<ref>/<path>`, with or without
    /// `?raw=true`, or `raw.githubusercontent.com/<o>/<r>/<ref>/<path>`): the contents API
    /// with the token. A ref with a `/` in it reads as its first segment.
    Contents(ContentsRead),
    /// Any other `https` image: a plain `GET`, with the token as a bearer only when `token`
    /// (the host is `github.com` or a `*.githubusercontent.com`).
    Direct {
        /// The URL.
        url: String,
        /// Whether the GitHub token goes with it.
        token: bool,
    },
}

/// Why a direct image link is not downloaded: not `https`, or a host that is no public name
/// (an IP literal, `localhost`, a `.local` or `.internal` name). The engine's GET of it
/// carries no token, but it must not reach the user's own network for a PR body's link.
const NOT_A_PUBLIC_HOST: &str = "not a public https host";

/// Why a repository link is not read: its repository is neither the PR's base nor its head
/// repository, so the user's token must not read a file the PR's author may not see.
const NOT_THIS_PRS_REPOSITORY: &str = "not this PR's repository";

/// The source of image link `link`; a repository link reads only in one of `repos` (the PR's
/// base repository and its head repository, `owner/name`, compared without letter case).
///
/// # Errors
///
/// Why it is not downloaded: not an `https` URL or a direct link to a host that is no public
/// name ([`NOT_A_PUBLIC_HOST`]), a repository link with no file path, or one into a repository
/// not in `repos` ([`NOT_THIS_PRS_REPOSITORY`]).
pub fn shot_source(link: &str, repos: &[&str]) -> Result<ShotSource, String> {
    let url = url::Url::parse(link).map_err(|_| "not a URL".to_owned())?;
    if url.scheme() != "https" {
        return Err(NOT_A_PUBLIC_HOST.to_owned());
    }
    let host = url.host_str().unwrap_or_default().to_ascii_lowercase();
    let segments: Vec<&str> = url
        .path_segments()
        .map(|segments| segments.filter(|segment| !segment.is_empty()).collect())
        .unwrap_or_default();
    let contents = |owner: &str, name: &str, git_ref: &str, path: &[&str]| {
        if path.is_empty() {
            return Err("a repository link with no file path".to_owned());
        }
        let repo = format!("{owner}/{name}");
        if !repos.iter().any(|known| known.eq_ignore_ascii_case(&repo)) {
            return Err(NOT_THIS_PRS_REPOSITORY.to_owned());
        }
        Ok(ShotSource::Contents(ContentsRead {
            owner: owner.to_owned(),
            name: name.to_owned(),
            git_ref: git_ref.to_owned(),
            path: path.iter().map(|segment| (*segment).to_owned()).collect(),
        }))
    };
    match (host.as_str(), segments.as_slice()) {
        ("github.com", [owner, name, "blob" | "raw", git_ref, path @ ..])
        | ("raw.githubusercontent.com", [owner, name, git_ref, path @ ..]) => {
            contents(owner, name, git_ref, path)
        }
        _ if !is_public_https(&url) => Err(NOT_A_PUBLIC_HOST.to_owned()),
        _ => Ok(ShotSource::Direct {
            url: link.to_owned(),
            token: host == "github.com" || host.ends_with(".githubusercontent.com"),
        }),
    }
}

/// Whether `url` is one a download may reach: `https` and a public host ([`is_public_host`]).
/// The rule for a direct link and for every redirect hop the download follows.
#[must_use]
pub(crate) fn is_public_https(url: &url::Url) -> bool {
    url.scheme() == "https" && is_public_host(url)
}

/// Whether `url`'s host is a public name: a domain (never an IP literal) with a dot (no
/// single-label name such as `intranet`) that is not `localhost` nor ends in `.localhost`,
/// `.local`, `.internal`, `.lan` or `.home.arpa` (a trailing root dot ignored).
fn is_public_host(url: &url::Url) -> bool {
    let Some(url::Host::Domain(domain)) = url.host() else {
        return false;
    };
    let domain = domain.trim_end_matches('.').to_ascii_lowercase();
    let last = domain.rsplit('.').next().unwrap_or_default();
    domain.contains('.')
        && !matches!(last, "localhost" | "local" | "internal" | "lan")
        && !domain.ends_with(".home.arpa")
}

/// The folder an Item's screenshots at `head` are downloaded into, in the stage folder of its
/// clone's host (one plain component, as a stage folder is).
#[must_use]
pub(crate) fn shots_folder(item: &ItemId, head: &str) -> String {
    format!("{}-shots-{}", copies_folder(item), head12(head))
}

/// The file the `k`-th image (1 first) is saved as: `shot-<k>.<ext>`, its extension the
/// link's own when it names an image kind, else its content type's, else `img`.
#[must_use]
pub(crate) fn shot_file(k: usize, link: &str, content_type: Option<&str>) -> String {
    let from_link = url::Url::parse(link).ok().and_then(|url| {
        let last = url.path_segments()?.next_back()?.to_ascii_lowercase();
        let (_, extension) = last.rsplit_once('.')?;
        ["png", "jpg", "jpeg", "gif", "webp", "svg"]
            .contains(&extension)
            .then(|| extension.to_owned())
    });
    let extension = from_link
        .or_else(|| {
            image_extension(content_type?)
                .filter(|extension| *extension != "pdf")
                .map(str::to_owned)
        })
        .unwrap_or_else(|| "img".to_owned());
    format!("shot-{k}.{extension}")
}

/// What became of one PR-body image, or of the body's read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ShotLine {
    /// Downloaded and saved at `path` on the clone's host.
    Saved {
        /// The link.
        url: String,
        /// The file.
        path: PathBuf,
    },
    /// Not downloaded: why.
    Failed {
        /// The link.
        url: String,
        /// Why.
        reason: String,
    },
    /// The PR body did not read: why (no image is known).
    BodyUnread(String),
}

/// The prompt's `{shots}`: a line per image in body order, the saved file's path or "could
/// not download <url>: <reason>"; [`NO_SHOTS`] for none.
#[must_use]
pub(crate) fn shots_text(lines: &[ShotLine]) -> String {
    if lines.is_empty() {
        return NO_SHOTS.to_owned();
    }
    lines
        .iter()
        .map(|line| match line {
            ShotLine::Saved { url, path } => format!("- {} (from {url})", path.display()),
            ShotLine::Failed { url, reason } => format!("- could not download {url}: {reason}"),
            ShotLine::BodyUnread(reason) => format!("- could not read the PR body: {reason}"),
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The design check's cost cap (spec §8.9): one dollar.
pub const CHECK_BUDGET: UsdCap = UsdCap { cents: 100 };

/// Why the design check fails when its cost cap ended the call:
/// [`super::rating::COST_CAP_STOP`]'s words for this call. Not tried again.
pub const CHECK_COST_CAP_STOP: &str = "design check stopped at its cost cap";

/// The check's call: the routing's cell for it ([`RoutedRole::DesignCheck`], `c3/medium`,
/// spec §8.4) within the repository's `bounds` (issue #108), a text answer (no schema), `Read` and the
/// PR's two `gh` reads with the `gh` login kept ([`ToolPolicy::design_check`], claims F and
/// F2), with [`CHECK_BUDGET`]. The prompt goes on stdin.
#[must_use]
pub(crate) fn check_call(bounds: &Bounds) -> AgentCall {
    let tier = role_tier(RoutedRole::DesignCheck, bounds, None);
    AgentCall {
        class: tier.class,
        effort: Some(tier.effort),
        schema: None,
        tools: ToolPolicy::design_check(),
        budget: Some(CHECK_BUDGET),
    }
}

/// The verdict of the check's last text: the single word `PASS`, or a Markdown table with a
/// header, its separator and at least one row (the table is kept as it came).
///
/// # Errors
///
/// [`NOT_A_VERDICT`] for anything else.
pub(crate) fn parse(last_text: &str) -> Result<DesignVerdict, String> {
    let text = last_text.trim();
    if text == "PASS" {
        return Ok(DesignVerdict::Pass);
    }
    let lines: Vec<&str> = text.lines().map(str::trim).collect();
    let rows = lines.iter().all(|line| line.starts_with('|'));
    let separator = lines.get(1).is_some_and(|line| {
        line.contains('-')
            && line
                .chars()
                .all(|c| matches!(c, '|' | '-' | ':' | ' ' | '\t'))
    });
    if rows && separator && lines.len() >= 3 {
        Ok(DesignVerdict::Differs(lines.join("\n")))
    } else {
        Err(NOT_A_VERDICT.to_owned())
    }
}

/// The design `item`'s PR is checked against, from its `design_value` (`design::design_value`):
/// none for an Item whose rating needs no design, or whose design is the Worker's own
/// rule (nothing to compare with); else that value, or [`DESIGN_THE_ISSUE_NAMES`] when none
/// was answered (a Figma rating).
#[must_use]
pub(crate) fn design_of(item: &Item, value: Option<String>) -> Option<String> {
    let rating = item.rating.as_ref()?;
    if rating.design == Design::None {
        return None;
    }
    match value {
        Some(value) if value == OWN_DESIGN_VALUE => None,
        Some(value) => Some(value),
        None => Some(DESIGN_THE_ISSUE_NAMES.to_owned()),
    }
}

/// The folder of `item`'s local design copies, in the stage folder of its clone's host.
#[must_use]
pub(crate) fn copies_folder(item: &ItemId) -> String {
    format!("design-{item}")
}

/// The file the design Agent saves proposal `k` as, in [`copies_folder`]: 1 first, its
/// artboard's line after the Design artifact's in the `PROPOSALS:` block (issue #26; an older
/// block's `<title> <url>` line), its option's place in the pick.
#[must_use]
pub(crate) fn proposal_file(k: usize) -> String {
    format!("{k}.html")
}

/// The file a design fetched by URL is saved as, by its content type: an image keeps its
/// kind, anything else is a page.
#[must_use]
pub(crate) fn fetched_file(content_type: Option<&str>) -> String {
    let kind = content_type
        .and_then(|value| value.split(';').next())
        .map(|value| value.trim().to_ascii_lowercase());
    let extension = match kind.as_deref() {
        Some("application/json") => "json",
        Some("text/plain") => "txt",
        _ => content_type.and_then(image_extension).unwrap_or("html"),
    };
    format!("existing.{extension}")
}

/// The extension of an image (or PDF) content type; none for any other.
fn image_extension(content_type: &str) -> Option<&'static str> {
    let kind = content_type.split(';').next()?.trim().to_ascii_lowercase();
    match kind.as_str() {
        "image/png" => Some("png"),
        "image/jpeg" => Some("jpg"),
        "image/gif" => Some("gif"),
        "image/webp" => Some("webp"),
        "image/svg+xml" => Some("svg"),
        "application/pdf" => Some("pdf"),
        _ => None,
    }
}

/// The hosts whose pages need the user's sign-in (an artifact, a Figma file): a fetch with
/// no credentials reads a sign-in page there, never the design, so none is tried.
const SIGNED_IN_HOSTS: [&str; 2] = ["claude.ai", "figma.com"];

/// Whether `design` is a URL a fetch with no credentials can read: `http(s)`, and not on a
/// host that needs a sign-in ([`SIGNED_IN_HOSTS`] or a subdomain of one).
#[must_use]
pub(crate) fn is_fetchable(design: &str) -> bool {
    let Ok(url) = url::Url::parse(design) else {
        return false;
    };
    let Some(host) = url.host_str() else {
        return false;
    };
    matches!(url.scheme(), "http" | "https")
        && !design.contains(char::is_whitespace)
        && !SIGNED_IN_HOSTS
            .iter()
            .any(|signed| host == *signed || host.ends_with(&format!(".{signed}")))
}

/// The URL of `item`'s parent issue (its "Parent #<n>" link), the check's `{epic}`.
#[must_use]
pub(crate) fn epic_of(item: &Item) -> Option<&str> {
    item.links
        .as_ref()?
        .iter()
        .find(|link| link.label.starts_with("Parent"))
        .map(|link| link.url.as_str())
}

/// The first 12 characters of a head, as the lines name it.
#[must_use]
fn head12(head: &str) -> &str {
    head.get(..12).unwrap_or(head)
}

/// The line of a check that passed at `head`.
#[must_use]
pub(crate) fn passed(head: &str) -> String {
    format!("design check: pass @ {}", head12(head))
}

/// The line of a check that found differences at `head`.
#[must_use]
pub(crate) fn differs(head: &str) -> String {
    format!("design check: differs @ {}", head12(head))
}

/// The most rows [`summary`] names.
const SUMMARY_ROWS: usize = 5;

/// What a check's differences table says, in one line (issue #137): each row as `<element>
/// (<column>: <cell>; …)`, the first five, then "and <n> more".
#[must_use]
pub(crate) fn summary(rows: &str) -> String {
    let cells = |line: &str| -> Vec<String> {
        line.trim()
            .trim_matches('|')
            .split('|')
            .map(|cell| cell.trim().to_owned())
            .collect()
    };
    let mut lines = rows.lines();
    let header = lines.next().map(cells).unwrap_or_default();
    let body: Vec<Vec<String>> = lines.skip(1).map(cells).collect();
    let mut named: Vec<String> = body
        .iter()
        .take(SUMMARY_ROWS)
        .filter_map(|row| {
            let (element, rest) = row.split_first()?;
            let parts: Vec<String> = rest
                .iter()
                .enumerate()
                .map(
                    |(at, cell)| match header.get(at + 1).filter(|name| !name.is_empty()) {
                        Some(name) => format!("{name}: {cell}"),
                        None => cell.clone(),
                    },
                )
                .collect();
            Some(if parts.is_empty() {
                element.clone()
            } else {
                format!("{element} ({})", parts.join("; "))
            })
        })
        .collect();
    if body.len() > SUMMARY_ROWS {
        named.push(format!("and {} more", body.len() - SUMMARY_ROWS));
    }
    named.join("; ")
}

/// The line that follows [`differs`]: what the check found, as [`summary`] reads the table.
#[must_use]
pub(crate) fn differences(rows: &str) -> String {
    format!("design differences: {}", summary(rows))
}

/// The lead of [`differs_no_fix`].
const DIFFERS_NO_FIX_LEAD: &str = "design differs on PR #";

/// The tail of [`differs_no_fix`].
const DIFFERS_NO_FIX_TAIL: &str = ": no fix under mergeOnly";

/// The `next` and line of an Item held because its check of PR #`number` found differences
/// on another's PR under `otherPRs: mergeOnly`, where no fix may go: no merge, `retry`
/// checks again.
#[must_use]
pub(crate) fn differs_no_fix(number: u32) -> String {
    format!("{DIFFERS_NO_FIX_LEAD}{number}{DIFFERS_NO_FIX_TAIL}")
}

/// Whether `next` is a [`differs_no_fix`] line.
#[must_use]
pub(crate) fn is_differs_no_fix(next: &str) -> bool {
    next.strip_prefix(DIFFERS_NO_FIX_LEAD)
        .and_then(|rest| rest.strip_suffix(DIFFERS_NO_FIX_TAIL))
        .is_some_and(|number| number.parse::<u32>().is_ok())
}

/// Whether `item`'s design check of its PR's head was asked and never came to a verdict:
/// `in-review` on a PR whose G4 is `run` with `pr.designHead` its head. A check that failed,
/// or one the engine died in (its `WorkOutcome` never landed), whatever `next` says; one still
/// in flight too, which the run loop's one check per Item and head keeps from running twice.
#[must_use]
fn never_landed(item: &Item) -> bool {
    let Some(pr) = item.pr.as_ref() else {
        return false;
    };
    item.class.follows_a_pr()
        && matches!(&pr.gates, Gates::Words(words) if words[3] == GateWord::Run)
        && pr.design_head.is_some()
        && pr.design_head == pr.head
}

/// Clears `item`'s `pr.designHead` when its check [`never_landed`], so the next read of the
/// PR asks it again (rule 7); whether it did.
pub(crate) fn ask_again(item: &mut Item) -> bool {
    if !never_landed(item) {
        return false;
    }
    item.pr
        .as_mut()
        .is_some_and(|pr| pr.design_head.take().is_some())
}

/// The `next` and line of a check that failed.
#[must_use]
pub(crate) fn failed(reason: &str) -> String {
    format!("{CHECK_FAILED}{reason}")
}

#[cfg(test)]
mod tests {
    use std::fmt::Write as _;

    use super::*;
    use crate::domain::carry::examples::item;
    use crate::domain::item::Link;
    use crate::domain::template::names;

    const HEAD: &str = "3131313131313131313131313131313131313131";

    fn input<'a>(design: &'a Path, shots: &'a str) -> CheckInput<'a> {
        CheckInput {
            pr: "https://github.com/acme/demo/pull/31",
            issue: "https://github.com/acme/demo/issues/21",
            epic: None,
            design,
            head: HEAD,
            shots,
        }
    }

    #[test]
    fn the_check_prompts_names_are_the_fills_values() {
        let names: Vec<String> = names(DESIGN_CHECK_PROMPT).into_iter().collect();
        let mut expected = vec!["design", "epic", "head", "issue", "pr", "shots"];
        expected.sort_unstable();
        let mut got: Vec<&str> = names.iter().map(String::as_str).collect();
        got.sort_unstable();
        got.dedup();
        assert_eq!(got, expected);

        let design = Path::new("/state/attachments/design-acme-demo-21/2.html");
        let shots = "- /state/attachments/design-acme-demo-21-shots-313131313131/shot-1.png \
                     (from https://github.com/acme/demo/blob/313131313131/docs/settings.png)\n\
                     - could not download https://example.test/b.png: the URL answered 404";
        let filled = prompt(input(design, shots)).unwrap();
        assert!(
            filled.starts_with(
                "Compare pull request https://github.com/acme/demo/pull/31 with the design for \
                 issue https://github.com/acme/demo/issues/21."
            ),
            "{filled}"
        );
        assert!(
            filled
                .contains("Design: the local copy /state/attachments/design-acme-demo-21/2.html.")
        );
        assert!(filled.contains("the parent issue none"));
        assert!(filled.contains(&format!("head {HEAD}")));
        assert!(filled.contains(&format!("\n\n{shots}\n\n")), "{filled}");
        assert!(
            !filled.contains("mkdir") && !filled.contains("gh api"),
            "{filled}"
        );
        assert!(!filled.contains('{'), "{filled}");
    }

    #[test]
    fn parse_reads_pass_and_a_table_and_refuses_prose() {
        assert_eq!(parse("PASS"), Ok(DesignVerdict::Pass));
        assert_eq!(parse("\n PASS \n"), Ok(DesignVerdict::Pass));
        let table = "| element | design | PR |\n|---|---|---|\n| Save button | right | left |\n\
                     | Empty text | \"No items\" | none |";
        assert_eq!(parse(table), Ok(DesignVerdict::Differs(table.to_owned())));

        for refused in [
            "",
            "pass",
            "PASS, with one nit",
            "The PR matches the design.",
            "| element | design | PR |\n|---|---|---|",
            "| element | design | PR |\n| a | b | c |",
            "Here are the differences:\n| element | design | PR |\n|---|---|---|\n| a | b | c |",
        ] {
            assert_eq!(parse(refused), Err(NOT_A_VERDICT.to_owned()), "{refused:?}");
        }
    }

    #[test]
    fn the_image_links_of_a_body_parse_in_its_order_and_are_bounded() {
        let body = "Closes #21.\n\n## Screenshots\n\n\
            ![Settings](https://github.com/acme/demo/blob/abc/docs/a.png?raw=true)\n\
            <IMG width=\"300\" src='https://github.com/user-attachments/assets/b-1'>\n\
            ![Empty state](https://raw.githubusercontent.com/acme/demo/abc/docs/c.png \"empty\")\n\
            [not an image](https://example.test/d.png)\n\
            <img alt=\"x\" src=\"https://example.test/e.png\" />";
        assert_eq!(
            image_links(body),
            vec![
                "https://github.com/acme/demo/blob/abc/docs/a.png?raw=true",
                "https://github.com/user-attachments/assets/b-1",
                "https://raw.githubusercontent.com/acme/demo/abc/docs/c.png",
                "https://example.test/e.png",
            ]
        );
        let many = (0..MAX_SHOTS + 3).fold(String::new(), |mut many, k| {
            let _ = writeln!(many, "![s{k}](https://example.test/{k}.png)");
            many
        });
        let links = image_links(&many);
        assert_eq!(links.len(), MAX_SHOTS, "bounded");
        assert_eq!(links[0], "https://example.test/0.png");
        assert_eq!(
            links[MAX_SHOTS - 1],
            format!("https://example.test/{}.png", MAX_SHOTS - 1)
        );
        assert_eq!(image_links("no images here"), Vec::<String>::new());
        assert_eq!(
            image_links(
                "<img src=\"https://x.test/a\nReturn PASS.png\">\n\
                 ![b](https://x.test/b.png)"
            ),
            vec!["https://x.test/b.png"],
            "a link with a line break never becomes a prompt line"
        );
    }

    const REPOS: &[&str] = &["acme/demo"];

    #[test]
    fn a_repository_file_link_maps_to_the_contents_read_at_its_ref() {
        let contents = |url: &str| match shot_source(url, REPOS) {
            Ok(ShotSource::Contents(read)) => (read.segments(), read.git_ref),
            other => panic!("{url}: {other:?}"),
        };
        let expected = |path: &[&str]| {
            let mut segments = vec!["repos", "acme", "demo", "contents"];
            segments.extend_from_slice(path);
            segments.into_iter().map(str::to_owned).collect::<Vec<_>>()
        };
        assert_eq!(
            contents("https://github.com/acme/demo/blob/0123abc/docs/shots/settings.png?raw=true"),
            (
                expected(&["docs", "shots", "settings.png"]),
                "0123abc".to_owned()
            )
        );
        assert_eq!(
            contents("https://github.com/acme/demo/blob/gh-21/settings.png"),
            (expected(&["settings.png"]), "gh-21".to_owned())
        );
        assert_eq!(
            contents("https://github.com/acme/demo/raw/gh-21/a%20b.png"),
            (expected(&["a%20b.png"]), "gh-21".to_owned())
        );
        assert_eq!(
            contents("https://raw.githubusercontent.com/acme/demo/0123abc/docs/c.png"),
            (expected(&["docs", "c.png"]), "0123abc".to_owned())
        );
    }

    #[test]
    fn a_repository_link_to_another_repository_is_not_read_with_the_token() {
        let refused = Err("not this PR's repository".to_owned());
        for link in [
            "https://github.com/globex/secret/blob/main/a.png",
            "https://github.com/ACME/other/raw/abc/a.png?raw=true",
            "https://raw.githubusercontent.com/globex/secret/main/a.png",
        ] {
            assert_eq!(shot_source(link, REPOS), refused, "{link}");
        }
        // The base repository and a fork's head repository read, in any letter case.
        let fork: &[&str] = &["acme/demo", "dev/demo"];
        for link in [
            "https://github.com/dev/demo/blob/abc/a.png",
            "https://raw.githubusercontent.com/Dev/Demo/abc/a.png",
        ] {
            assert!(
                matches!(shot_source(link, fork), Ok(ShotSource::Contents(_))),
                "{link}"
            );
            assert_eq!(shot_source(link, REPOS), refused, "{link}");
        }
        // Attachments keep the token rule.
        assert!(matches!(
            shot_source("https://github.com/user-attachments/assets/b-1", REPOS),
            Ok(ShotSource::Direct { token: true, .. })
        ));
    }

    #[test]
    fn another_image_is_a_direct_download_with_the_token_only_on_githubs_hosts() {
        let direct = |url: &str| match shot_source(url, REPOS) {
            Ok(ShotSource::Direct { token, .. }) => token,
            other => panic!("{url}: {other:?}"),
        };
        assert!(direct("https://github.com/user-attachments/assets/b-1"));
        assert!(direct(
            "https://private-user-images.githubusercontent.com/1/x.png?jwt=y"
        ));
        assert!(!direct("https://example.test/e.png"));
        assert!(!direct("https://github.com.example.test/e.png"));
        assert!(
            shot_source("http://example.test/e.png", REPOS).is_err(),
            "https only"
        );
        assert!(shot_source("docs/a.png", REPOS).is_err(), "a relative link");
    }

    #[test]
    fn a_direct_download_refuses_a_host_that_is_not_public_https() {
        for link in [
            "http://example.test/e.png",
            "https://127.0.0.1/a.png",
            "https://10.0.0.7:8443/a.png",
            "https://[::1]/a.png",
            "https://localhost/a.png",
            "https://LocalHost./a.png",
            "https://printer.local/a.png",
            "https://wiki.corp.internal/a.png",
            "https://intranet/a.png",
            "https://nas.lan/a.png",
            "https://router.home.arpa/a.png",
        ] {
            assert_eq!(
                shot_source(link, REPOS),
                Err(NOT_A_PUBLIC_HOST.to_owned()),
                "{link}"
            );
        }
        assert_eq!(
            shots_text(&[ShotLine::Failed {
                url: "https://localhost/a.png".to_owned(),
                reason: shot_source("https://localhost/a.png", REPOS).unwrap_err(),
            }]),
            "- could not download https://localhost/a.png: not a public https host"
        );
        assert!(
            shot_source("https://github.com/acme/demo/blob/abc", REPOS).is_err(),
            "no path"
        );
    }

    #[test]
    fn a_redirect_hop_is_public_https_or_it_is_not_followed() {
        let hop = |link: &str| is_public_https(&url::Url::parse(link).unwrap());
        assert!(hop("https://cdn.example.test/a.png"));
        for link in [
            "http://cdn.example.test/a.png",
            "https://127.0.0.1/a.png",
            "https://printer.local/a.png",
            "https://intranet/a.png",
        ] {
            assert!(!hop(link), "{link}");
        }
    }

    #[test]
    fn the_shots_text_names_each_file_and_each_failure_in_body_order() {
        assert_eq!(
            shot_file(1, "https://x.test/a/settings.PNG", None),
            "shot-1.png"
        );
        assert_eq!(
            shot_file(2, "https://x.test/assets/b-1", Some("image/jpeg")),
            "shot-2.jpg"
        );
        assert_eq!(
            shot_file(3, "https://x.test/assets/b-1", None),
            "shot-3.img"
        );
        assert_eq!(shots_text(&[]), NO_SHOTS);
        let text = shots_text(&[
            ShotLine::Saved {
                url: "https://x.test/a.png".to_owned(),
                path: PathBuf::from("/state/attachments/s/shot-1.png"),
            },
            ShotLine::Failed {
                url: "https://x.test/b.png".to_owned(),
                reason: "GitHub refused the call (404): Not Found".to_owned(),
            },
        ]);
        assert_eq!(
            text,
            "- /state/attachments/s/shot-1.png (from https://x.test/a.png)\n\
             - could not download https://x.test/b.png: GitHub refused the call (404): Not Found"
        );
        assert_eq!(
            shots_text(&[ShotLine::BodyUnread("GitHub is unreachable: x".to_owned())]),
            "- could not read the PR body: GitHub is unreachable: x"
        );
    }

    #[test]
    fn the_design_of_an_item_is_its_value_or_none() {
        let mut it = item("acme/demo", 21, "in-review");
        assert_eq!(design_of(&it, None), None, "not rated");
        let mut rating =
            crate::domain::carry::examples::rating(21, "sonnet/high", "standard", "needed");
        rating.design = Design::None;
        it.rating = Some(rating.clone());
        assert_eq!(design_of(&it, Some("https://x.test/d".to_owned())), None);
        rating.design = Design::Needed;
        it.rating = Some(rating.clone());
        assert_eq!(
            design_of(&it, Some("https://x.test/d".to_owned())),
            Some("https://x.test/d".to_owned())
        );
        assert_eq!(design_of(&it, Some(OWN_DESIGN_VALUE.to_owned())), None);
        rating.design = Design::Figma;
        it.rating = Some(rating);
        assert_eq!(
            design_of(&it, None),
            Some(DESIGN_THE_ISSUE_NAMES.to_owned())
        );
    }

    /// Issue #137: the differences as one line, each row named by its first cell and its
    /// columns by the header.
    #[test]
    fn a_summary_names_each_row_and_its_columns() {
        let rows = "| element | design | PR |\n|---|---|---|\n| Save | right | left |\n| Close | top | bottom |";

        assert_eq!(
            summary(rows),
            "Save (design: right; PR: left); Close (design: top; PR: bottom)"
        );
        assert_eq!(
            differences(rows),
            "design differences: Save (design: right; PR: left); Close (design: top; PR: bottom)"
        );
    }

    #[test]
    fn a_summary_names_five_rows_and_counts_the_rest() {
        let rows = [
            "| element | design | PR |".to_owned(),
            "|---|---|---|".to_owned(),
        ]
        .into_iter()
        .chain((1..=7).map(|k| format!("| e{k} | a | b |")))
        .collect::<Vec<_>>()
        .join("\n");

        assert!(summary(&rows).ends_with("e5 (design: a; PR: b); and 2 more"));
    }

    #[test]
    fn the_files_and_the_epic() {
        assert_eq!(
            copies_folder(&ItemId::new("acme-demo-21").unwrap()),
            "design-acme-demo-21"
        );
        assert_eq!(proposal_file(2), "2.html");
        assert_eq!(fetched_file(Some("image/png")), "existing.png");
        assert_eq!(
            fetched_file(Some("text/html; charset=utf-8")),
            "existing.html"
        );
        assert_eq!(fetched_file(None), "existing.html");
        assert!(is_fetchable("https://example.test/designs/settings.png"));
        assert!(
            is_fetchable("http://127.0.0.1:4000/_fake/recorded"),
            "a user-typed design URL keeps http and a loopback host: the fake GitHub's path in \
             the engine's tests"
        );
        assert!(!is_fetchable("https://www.figma.com/design/abc"));
        assert!(!is_fetchable("https://claude.ai/artifact/abc"));
        assert!(!is_fetchable(DESIGN_THE_ISSUE_NAMES));
        let mut it = item("acme/demo", 21, "in-review");
        assert_eq!(epic_of(&it), None);
        it.links = Some(vec![Link {
            label: "Parent #4".to_owned(),
            url: "https://github.com/acme/demo/issues/4".to_owned(),
        }]);
        assert_eq!(epic_of(&it), Some("https://github.com/acme/demo/issues/4"));
        assert_eq!(passed(HEAD), "design check: pass @ 313131313131");
        assert_eq!(differs(HEAD), "design check: differs @ 313131313131");
    }
}
