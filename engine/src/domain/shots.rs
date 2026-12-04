//! A PR's screenshots (issue #131): a Worker cannot push, so it saves each PNG in its
//! worktree's [`SHOTS_DIR`] (never committed) and names it in its PR text with a marker,
//! `![Before](shot:before-sidebar.png)` ([`markers`]). The engine opens the PR with each marker
//! as a plain line ([`pending`]: never a broken `shot:` link), then pushes the named files to
//! the orphan branch [`branch`] (`assets/pr-<n>`, its files under `pr-<n>/`; `work::shots`) and
//! edits the PR's body to the images ([`rewritten`]: each uploaded marker an image of
//! [`url`], `&v=<the upload's tree>` so a new image under the same name is a new URL; each one
//! that did not upload the plain line). A new PR text on the open PR does the same.
//!
//! What a marker names is one file name ([`is_shot_name`]): no folder, no `..`, a `.png`.

use std::fmt::Write as _;

// `regex!` hides an `expect` on its literal; it cannot fire: each literal here compiles in the
// tests of `has_image` and `with_qa`.
use regex::regex;

use super::{AssetId, RepoName};

/// The worktree folder a Worker saves its screenshots in (never committed: the folder holds a
/// `.gitignore` of `*`).
pub const SHOTS_DIR: &str = ".jarvis/shots";

/// The marker's link prefix: `![<alt>](shot:<file>)`.
const SCHEME: &str = "shot:";

/// The longest screenshot file name read.
const MAX_NAME: usize = 100;

/// One marker of a PR text: its alt text and the file it names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shot {
    /// The image's alt text (`Before`).
    pub alt: String,
    /// The file name in [`SHOTS_DIR`] (`before-sidebar.png`), as written.
    pub file: String,
}

/// What a push of a PR's screenshots came to (`work::shots`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShotsOutcome {
    /// The orphan branch holds `files` (those of the markers found in the worktree); `version`
    /// names the upload (its tree, 12 characters).
    Pushed {
        /// The files pushed.
        files: Vec<String>,
        /// The upload's tree, short.
        version: String,
    },
    /// The write guard held the push.
    Guarded,
    /// Nothing was pushed, and why.
    NotRun(String),
}

/// Whether `name` is a screenshot file name a marker may name: a `.png` file name of letters,
/// digits, `.`, `_` and `-`, not led by `.`, at most 100 characters (no folder, no `..`).
#[must_use]
pub fn is_shot_name(name: &str) -> bool {
    name.len() <= MAX_NAME
        && !name.starts_with('.')
        && !name.contains("..")
        && name.to_ascii_lowercase().ends_with(".png")
        && name.len() > ".png".len()
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

/// A marker at `rest`'s start: its alt, its file and its length.
fn marker_at(rest: &str) -> Option<(Shot, usize)> {
    let after = rest.strip_prefix("![")?;
    let close = after.find(']')?;
    let alt = &after[..close];
    if alt.contains('\n') || alt.contains('[') {
        return None;
    }
    let link = after[close..].strip_prefix("](")?.strip_prefix(SCHEME)?;
    let end = link.find(')')?;
    let file = &link[..end];
    if file.contains('\n') {
        return None;
    }
    let len = "![".len() + close + "](".len() + SCHEME.len() + end + ")".len();
    Some((
        Shot {
            alt: alt.to_owned(),
            file: file.trim().to_owned(),
        },
        len,
    ))
}

/// `body` with each marker replaced by `with(shot)`.
fn replace(body: &str, mut with: impl FnMut(&Shot) -> String) -> String {
    let mut out = String::with_capacity(body.len());
    let mut rest = body;
    while let Some(at) = rest.find("![") {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        if let Some((shot, len)) = marker_at(rest) {
            out.push_str(&with(&shot));
            rest = &rest[len..];
        } else {
            out.push_str("![");
            rest = &rest["![".len()..];
        }
    }
    out.push_str(rest);
    out
}

/// Each marker of `body`, in order (a file named twice is listed once per marker).
#[must_use]
pub fn markers(body: &str) -> Vec<Shot> {
    let mut found = Vec::new();
    replace(body, |shot| {
        found.push(shot.clone());
        String::new()
    });
    found
}

/// The files `body`'s markers name that may be uploaded ([`is_shot_name`]), each once, in order.
#[must_use]
pub fn files(body: &str) -> Vec<String> {
    let mut files: Vec<String> = Vec::new();
    for shot in markers(body) {
        if is_shot_name(&shot.file) && !files.contains(&shot.file) {
            files.push(shot.file);
        }
    }
    files
}

/// The orphan branch of PR #`number`'s screenshots.
#[must_use]
pub fn branch(number: u32) -> String {
    format!("assets/pr-{number}")
}

/// The URL of the screenshot `file` of `repo`'s PR #`number`, upload `version`: GitHub's blob
/// page with `?raw=true`, which shows in a private repository to a reader of it.
#[must_use]
pub fn url(repo: &RepoName, number: u32, file: &str, version: &str) -> String {
    format!(
        "https://github.com/{repo}/blob/{branch}/pr-{number}/{file}?raw=true&v={version}",
        branch = branch(number)
    )
}

/// The most QA screenshots one PR reuses.
pub const MAX_QA_SHOTS: usize = 4;

/// One screenshot of the QA run, reused as an "after" shot (issue #131): the file name its marker
/// names, its alt text and its asset in the HUD's asset store, whose bytes the push reads.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct QaShot {
    /// The marker's file name ([`qa_file`]).
    pub file: String,
    /// The marker's alt text (`After: <the test's title>`).
    pub alt: String,
    /// The screenshot in the asset store.
    pub asset: AssetId,
}

/// The file name of the QA screenshot of test `test`: `qa-<id>.png`, each character of the id
/// that a file name may not hold made a `-`. None for an empty id or a name [`is_shot_name`]
/// refuses.
#[must_use]
pub fn qa_file(test: &str) -> Option<String> {
    let id: String = test
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '_' | '-') {
                c
            } else {
                '-'
            }
        })
        .collect();
    let name = format!("qa-{id}.png");
    (!id.is_empty() && is_shot_name(&name)).then_some(name)
}

/// Whether `body` shows an image: a Markdown image (a marker too) or an `<img` tag.
#[must_use]
pub fn has_image(body: &str) -> bool {
    regex!(r"(?i)!\[[^\]\n]*\]\([^)\s]+|<img\b").is_match(body)
}

/// Whether a marker of `body` is an "after" shot: `after` in its alt text or its file name, in
/// any case.
#[must_use]
pub fn names_after(body: &str) -> bool {
    markers(body).iter().any(|shot| {
        shot.alt.to_ascii_lowercase().contains("after")
            || shot.file.to_ascii_lowercase().contains("after")
    })
}

/// `body` with a marker for each of `shots`: right after its `Screenshots` heading line when it
/// has one, else at its end under a bold `Screenshots` line, never a new heading (a PR
/// template's headings are the template's). The alt text loses `[`, `]` and line breaks, which a
/// marker cannot hold.
#[must_use]
pub fn with_qa(body: &str, shots: &[QaShot]) -> String {
    if shots.is_empty() {
        return body.to_owned();
    }
    let markers = shots
        .iter()
        .map(|shot| {
            let alt: String = shot
                .alt
                .chars()
                .filter(|c| !matches!(c, '[' | ']' | '\n' | '\r'))
                .collect();
            format!("![{alt}](shot:{})", shot.file)
        })
        .collect::<Vec<_>>()
        .join("\n\n");
    let heading = regex!(r"(?mi)^#{1,6}[ \t]+screenshots?\b.*$");
    if let Some(found) = heading.find(body) {
        let (head, tail) = body.split_at(found.end());
        return format!("{head}\n\n{markers}{tail}");
    }
    format!("{}\n\n**Screenshots**\n\n{markers}", body.trim_end())
}

/// A marker that is no image (yet, or at all): a plain line, never a `shot:` link.
fn plain(shot: &Shot) -> String {
    let mut line = String::from("_");
    if !shot.alt.trim().is_empty() {
        let _ = write!(line, "{}: ", shot.alt.trim());
    }
    let _ = write!(line, "screenshot `{}` not uploaded_", shot.file);
    line
}

/// `body` with each marker as a plain line: the PR's open, before its screenshots are pushed.
#[must_use]
pub fn pending(body: &str) -> String {
    replace(body, plain)
}

/// `body` after the push `outcome` of `repo`'s PR #`number`: each marker whose file was pushed
/// an image of [`url`], each other a plain line.
#[must_use]
pub fn rewritten(body: &str, repo: &RepoName, number: u32, outcome: &ShotsOutcome) -> String {
    replace(body, |shot| match outcome {
        ShotsOutcome::Pushed { files, version } if files.contains(&shot.file) => {
            format!(
                "![{}]({})",
                shot.alt,
                url(repo, number, &shot.file, version)
            )
        }
        _ => plain(shot),
    })
}

/// The history line of a push of PR #`number`'s screenshots.
#[must_use]
pub fn line(number: u32, wanted: usize, outcome: &ShotsOutcome) -> String {
    let branch = branch(number);
    match outcome {
        ShotsOutcome::Pushed { files, .. } if files.len() == wanted => {
            format!("pushed {} screenshot(s) to {branch}", files.len())
        }
        ShotsOutcome::Pushed { files, .. } => format!(
            "pushed {} of {wanted} screenshot(s) to {branch}: the others are not in {SHOTS_DIR}",
            files.len()
        ),
        ShotsOutcome::Guarded => format!("would push {wanted} screenshot(s) to {branch}"),
        ShotsOutcome::NotRun(reason) => format!("screenshots not pushed to {branch}: {reason}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::AssetId;

    fn repo() -> RepoName {
        RepoName::new("acme/demo").unwrap()
    }

    const BODY: &str = "## Screenshots\n\n![Before](shot:before-sidebar.png) ![After](shot:after-sidebar.png)\n\nSee ![x](https://example.com/a.png).";

    #[test]
    fn markers_are_read_in_order_and_other_images_are_left() {
        let found = markers(BODY);
        assert_eq!(
            found,
            vec![
                Shot {
                    alt: "Before".to_owned(),
                    file: "before-sidebar.png".to_owned()
                },
                Shot {
                    alt: "After".to_owned(),
                    file: "after-sidebar.png".to_owned()
                },
            ]
        );
    }

    #[test]
    fn a_name_with_a_folder_or_another_type_is_no_file_to_upload() {
        let body = "![a](shot:../x.png) ![b](shot:dir/x.png) ![c](shot:x.jpg) ![d](shot:.png) ![e](shot:ok_1.PNG) ![f](shot:ok_1.PNG)";
        assert_eq!(files(body), vec!["ok_1.PNG".to_owned()]);
    }

    #[test]
    fn the_pr_opens_with_no_shot_link() {
        let open = pending(BODY);
        assert!(!open.contains("shot:"), "{open}");
        assert!(open.contains("_Before: screenshot `before-sidebar.png` not uploaded_"));
        assert!(open.contains("![x](https://example.com/a.png)"));
    }

    #[test]
    fn a_pushed_marker_becomes_an_image_on_the_assets_branch() {
        let outcome = ShotsOutcome::Pushed {
            files: vec!["before-sidebar.png".to_owned()],
            version: "0123456789ab".to_owned(),
        };
        let body = rewritten(BODY, &repo(), 7, &outcome);
        assert!(body.contains(
            "![Before](https://github.com/acme/demo/blob/assets/pr-7/pr-7/before-sidebar.png?raw=true&v=0123456789ab)"
        ), "{body}");
        assert!(body.contains("_After: screenshot `after-sidebar.png` not uploaded_"));
        assert!(!body.contains("shot:"));
    }

    #[test]
    fn a_push_that_did_not_run_leaves_no_shot_link() {
        let body = rewritten(BODY, &repo(), 7, &ShotsOutcome::NotRun("no".to_owned()));
        assert_eq!(body, pending(BODY));
    }

    #[test]
    fn a_body_with_no_marker_is_unchanged() {
        let body = "Text with ![img](https://x/y.png) and ![ a stray bracket.";
        assert_eq!(pending(body), body);
        assert_eq!(markers(body), Vec::new());
    }

    #[test]
    fn the_line_names_the_files_left_out() {
        let outcome = ShotsOutcome::Pushed {
            files: vec!["a.png".to_owned()],
            version: "v".to_owned(),
        };
        assert_eq!(
            line(7, 2, &outcome),
            "pushed 1 of 2 screenshot(s) to assets/pr-7: the others are not in .jarvis/shots"
        );
        assert_eq!(
            line(7, 2, &ShotsOutcome::Guarded),
            "would push 2 screenshot(s) to assets/pr-7"
        );
    }

    fn qa(file: &str, alt: &str) -> QaShot {
        QaShot {
            file: file.to_owned(),
            alt: alt.to_owned(),
            asset: AssetId::new(format!("a-{file}")).unwrap(),
        }
    }

    #[test]
    fn a_body_with_an_image_or_an_img_tag_has_an_image() {
        assert!(has_image("Text\n\n![x](https://example.com/a.png)"));
        assert!(has_image("![After](shot:after.png)"));
        assert!(has_image("<img src=\"a.png\">"));
        assert!(!has_image(
            "N/A. The banner shows a new message. [link](https://x/y)"
        ));
    }

    #[test]
    fn a_marker_with_after_in_its_alt_or_file_is_an_after_shot() {
        assert!(names_after("![After](shot:a.png)"));
        assert!(names_after("![Sidebar](shot:after-sidebar.png)"));
        assert!(!names_after("![Before](shot:before.png)"));
        assert!(!names_after("![After](https://example.com/after.png)"));
    }

    #[test]
    fn a_qa_file_name_is_a_safe_png_name_of_the_test_id() {
        assert_eq!(qa_file("QA1").as_deref(), Some("qa-QA1.png"));
        assert_eq!(qa_file("a/../b c").as_deref(), Some("qa-a----b-c.png"));
        assert_eq!(qa_file(""), None);
    }

    #[test]
    fn qa_shots_go_under_the_screenshots_heading_or_at_the_end() {
        let shots = [qa("qa-QA1.png", "After: Sorts [by] name")];
        let under = with_qa("Intro.\n\n## Screenshots\n\nN/A\n\n## Notes\n\nx", &shots);
        assert_eq!(
            under,
            "Intro.\n\n## Screenshots\n\n![After: Sorts by name](shot:qa-QA1.png)\n\nN/A\n\n## Notes\n\nx"
        );
        let end = with_qa("Intro.", &shots);
        assert_eq!(
            end,
            "Intro.\n\n**Screenshots**\n\n![After: Sorts by name](shot:qa-QA1.png)"
        );
        assert_eq!(with_qa("Intro.", &[]), "Intro.");
    }
}
