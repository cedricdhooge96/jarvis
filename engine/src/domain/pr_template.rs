//! The repository's PR template and the PR body Jarvis opens with it (issue #88).
//!
//! Where the template comes from: the Setup's `prTemplate` row, the one path the Worker's prompt
//! names too (`worker::pr_template_text`). `setup_detect` finds it at the standard places
//! (`.github/pull_request_template.md`, `.github/PULL_REQUEST_TEMPLATE.md`,
//! `docs/pull_request_template.md`, `pull_request_template.md`), and the user may set any path.
//! `work::publish` reads the file at the pushed commit (`git show <head>:<path>`), and the rules
//! keep its [`Outline`] on the Item (`Item.pr_template`, engine-only) for the PR's open and a
//! later edit of its text.
//!
//! This module owns:
//!
//! - the template's [`Outline`] ([`outline`]): its headings in order (ATX headings only, never
//!   one inside a fenced code block or an HTML comment), its test section and its footer;
//! - the test section ([`is_test_heading`]): the first heading whose words name a test, a QA or
//!   a verification ("Test plan", "How has this been tested?", "QA", "Verification");
//! - the footer: the template's last line, when it is no heading (with the thematic break
//!   `---` directly above it, when the template has one there); the Setup's `prFooter` line
//!   (issue #130) replaces that line, keeps the break, and is always put back
//!   ([`without_footer`] for a repository with no template);
//! - the summary (issue #130, [`NO_SUMMARY`]): text above the template's first heading, or under
//!   a first template heading that names a summary ("Summary", "Description", "What …"); a
//!   body with none is a misfit the fit never repairs;
//! - the fit of a body to the outline ([`fit`]): the agent's sections in the template's order;
//!   the sections the body has in front of the template's first heading stay as written (issue
//!   #130: a repository's PR rules put its own Summary and How to test there, and nothing of
//!   the template can sit before them), except the two headings Jarvis writes itself; a heading
//!   the template does not have, after its first heading, made a bold line inside the section
//!   above it; Jarvis's additions (the QA results, the review notes) at the end of the section
//!   in front whose heading says "tested" ("How this was tested"), else of the test section,
//!   with no heading of their own; the issue's link line at the end, and the footer last;
//! - the misfits the fit repaired, as words ([`Fitted::misfits`]): the rules ask the Worker for
//!   its PR text once with them (`rules::pr_title_asks`).
//!
//! The fallback: with no template (no `prTemplate` row, or its file did not read)
//! `publish::body_of` appends its sections as before, each under its own `##` heading. A
//! template with no test section puts the additions at the end of the body, above the footer,
//! with no heading.
//!
//! Pure.

use serde::{Deserialize, Serialize};

use super::publish::MANUAL_QA;
use super::review::REVIEW_NOTES;

/// The most of a template's text the engine reads, in bytes.
pub const MAX_TEMPLATE_BYTES: usize = 64 * 1024;

/// What the engine keeps of a PR template (engine-only): its headings, its test section and its
/// footer.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Outline {
    /// Each heading's line, trimmed (`## Test plan`), in the template's order.
    pub headings: Vec<String>,
    /// The index in `headings` of the test section ([`is_test_heading`]); none without one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub test: Option<usize>,
    /// The footer's lines, its last the footer line; empty without one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub footer: Vec<String>,
}

/// One of Jarvis's additions to the body: its title (`Manual QA`) and its text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Addition<'a> {
    /// What it is, as a bold lead line.
    pub title: &'a str,
    /// Its lines.
    pub text: &'a str,
}

/// A body fitted to an outline ([`fit`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fitted {
    /// The body.
    pub body: String,
    /// What the agent's body broke and the fit repaired, one phrase each.
    pub misfits: Vec<String>,
}

/// The misfit of a body with no summary above the template's first heading (issue #130).
pub const NO_SUMMARY: &str = "the body has no summary above the template's first heading: \
     start it with a paragraph that says what changed and why";

/// The outline of `template`'s text: its headings, its test section, its footer.
#[must_use]
pub fn outline(template: &str) -> Outline {
    let lines = read_lines(template);
    let headings: Vec<String> = lines
        .iter()
        .filter(|line| line.heading.is_some())
        .map(|line| line.raw.trim().to_owned())
        .collect();
    let test = headings
        .iter()
        .position(|line| heading_of(line).is_some_and(|title| is_test_heading(&title)));
    let shown: Vec<&Line> = lines
        .iter()
        .filter(|line| line.visible && !line.text.trim().is_empty())
        .collect();
    let footer = match shown.as_slice() {
        [.., above, last] if last.heading.is_none() && is_break(&above.text) => {
            vec![above.text.trim().to_owned(), last.text.trim().to_owned()]
        }
        [.., last] if last.heading.is_none() && !is_break(&last.text) => {
            vec![last.text.trim().to_owned()]
        }
        _ => Vec::new(),
    };
    Outline {
        headings,
        test,
        footer,
    }
}

/// Whether a heading's `title` names a test section: a word `test`, `tests`, `testing`,
/// `tested`, `qa` or one that starts with `verif`, in any case.
#[must_use]
pub fn is_test_heading(title: &str) -> bool {
    words(title).iter().any(|word| {
        matches!(
            word.as_str(),
            "test" | "tests" | "testing" | "tested" | "qa"
        ) || word.starts_with("verif")
    })
}

/// `body` fitted to `outline`, with the Setup's footer line `footer` (its `prFooter`, issue
/// #130: none keeps the template's), the issue's `link` line and Jarvis's `additions` (see the
/// module's doc).
#[must_use]
pub fn fit(
    outline: &Outline,
    footer: Option<&str>,
    body: &str,
    link: Option<&str>,
    additions: &[Addition<'_>],
) -> Fitted {
    let mut misfits = Vec::new();
    let mut lines = read_lines(body);
    let footer = Footer::of(outline, footer);
    let footer_kept = take_footer(&footer.lines, &mut lines, &mut misfits);
    let Sorted {
        preamble,
        leading,
        mut sections,
    } = sort(outline, lines, &mut misfits);
    if !has_summary(outline, &preamble, &leading, &sections) {
        misfits.push(NO_SUMMARY.to_owned());
    }
    if sections.windows(2).any(|pair| pair[0].0 > pair[1].0) {
        misfits.push("the headings are not in the template's order".to_owned());
        sections.sort_by_key(|(index, ..)| *index);
    }
    let extra: Vec<String> = additions
        .iter()
        .filter(|addition| !addition.text.trim().is_empty())
        .map(|addition| format!("**{}**\n\n{}", addition.title, addition.text.trim()))
        .collect();
    // The section the additions close: the test section (made from the template's heading when
    // the body has none), else the end of the body.
    let tested_in_front = leading.iter().rposition(|(heading, _)| {
        heading_of(heading).is_some_and(|title| is_tested_heading(&title))
    });
    let test_at = outline
        .test
        .filter(|_| !extra.is_empty() && tested_in_front.is_none())
        .and_then(|at| Some((at, outline.headings.get(at)?)));
    if let Some((test, heading)) = test_at
        && !sections.iter().any(|(index, ..)| *index == test)
    {
        let at = sections
            .iter()
            .position(|(index, ..)| *index > test)
            .unwrap_or(sections.len());
        sections.insert(at, (test, heading.clone(), Vec::new()));
    }
    let mut parts: Vec<String> = Vec::new();
    let preamble = preamble.join("\n");
    if !preamble.trim().is_empty() {
        parts.push(preamble.trim().to_owned());
    }
    let mut placed = false;
    for (at, (heading, lines)) in leading.into_iter().enumerate() {
        let mut blocks = vec![heading];
        let text = lines.join("\n");
        if !text.trim().is_empty() {
            blocks.push(text.trim().to_owned());
        }
        if tested_in_front == Some(at) {
            blocks.extend(extra.iter().cloned());
            placed = true;
        }
        parts.push(blocks.join("\n\n"));
    }
    for (index, heading, lines) in sections {
        let mut blocks = vec![heading];
        let text = lines.join("\n");
        if !text.trim().is_empty() {
            blocks.push(text.trim().to_owned());
        }
        if test_at.is_some_and(|(test, _)| test == index) {
            blocks.extend(extra.iter().cloned());
            placed = true;
        }
        parts.push(blocks.join("\n\n"));
    }
    if !placed {
        parts.extend(extra);
    }
    parts.extend(link.map(str::to_owned));
    // A footer the body left out is a misfit; it is put back when the Setup sets it or the
    // template marks it as a footer with a thematic break above it (a last line alone may be a
    // checklist's).
    if !footer_kept && !footer.lines.is_empty() {
        misfits.push(footer.missing());
    }
    if footer_kept || footer.put_back {
        parts.push(footer.lines.join("\n"));
    }
    Fitted {
        body: parts.join("\n\n"),
        misfits,
    }
}

/// The body you get when the Setup sets a footer line `footer` and the repository has no PR
/// template (issue #130): the body's own copy of the line taken out, and its misfits (the line
/// missing, or text after it); the caller puts the line last.
#[must_use]
pub fn without_footer(body: &str, footer: &str) -> Fitted {
    let mut misfits = Vec::new();
    let mut lines = read_lines(body);
    if !take_footer(&[footer.to_owned()], &mut lines, &mut misfits) {
        misfits.push(Footer::set(footer).missing());
    }
    let body: Vec<String> = lines.into_iter().map(|line| line.raw).collect();
    Fitted {
        body: body.join("\n").trim().to_owned(),
        misfits,
    }
}

/// The footer a fitted body ends with ([`fit`]).
struct Footer {
    /// Its lines, its last the footer line; empty without one.
    lines: Vec<String>,
    /// Whether the fit puts it back when the body left it out.
    put_back: bool,
    /// Whether the Setup set it (`prFooter`), not the template.
    set: bool,
}

impl Footer {
    /// The Setup's footer line `set` (issue #130), with the template's thematic break above
    /// it when the template has one; else the template's footer, put back only when a break
    /// marks it.
    fn of(outline: &Outline, set: Option<&str>) -> Self {
        let Some(line) = set else {
            return Self {
                lines: outline.footer.clone(),
                put_back: outline.footer.len() > 1,
                set: false,
            };
        };
        let mut footer = Self::set(line);
        if let [above, _] = outline.footer.as_slice() {
            footer.lines.insert(0, above.clone());
        }
        footer
    }

    /// The Setup's footer line alone.
    fn set(line: &str) -> Self {
        Self {
            lines: vec![line.trim().to_owned()],
            put_back: true,
            set: true,
        }
    }

    /// The misfit of a body that left it out: the Setup's line named, so the Worker can write
    /// it.
    fn missing(&self) -> String {
        match self.lines.last() {
            Some(line) if self.set => format!("the footer line '{line}' is missing"),
            _ => "the footer line is missing".to_owned(),
        }
    }
}

/// Whether the body has a summary (issue #130): text above the template's first heading (its
/// own text before any heading, or a section of its own in front), or text in the template's
/// own first section when that heading names a summary ([`is_summary_heading`]).
fn has_summary(
    outline: &Outline,
    preamble: &[String],
    leading: &[(String, Vec<String>)],
    sections: &[(usize, String, Vec<String>)],
) -> bool {
    let shows = |lines: &[String]| {
        read_lines(&lines.join("\n"))
            .iter()
            .any(|line| line.visible)
    };
    let first_is_summary = outline
        .headings
        .first()
        .and_then(|line| heading_of(line))
        .is_some_and(|title| is_summary_heading(&title));
    shows(preamble)
        || leading.iter().any(|(_, lines)| shows(lines))
        || (first_is_summary
            && sections
                .iter()
                .any(|(index, _, lines)| *index == 0 && shows(lines)))
}

/// Whether a heading's `title` names a summary: a word `summary`, `description`, `overview`,
/// `what` or `why`, in any case ("Summary", "What does this PR do?").
fn is_summary_heading(title: &str) -> bool {
    words(title).iter().any(|word| {
        matches!(
            word.as_str(),
            "summary" | "description" | "overview" | "what" | "why"
        )
    })
}

/// A body's lines sorted to the places of the fit ([`fit`]).
struct Sorted {
    /// The text before the body's first heading.
    preamble: Vec<String>,
    /// The body's own sections in front of the template's first heading: each one's heading line
    /// as written and its lines.
    leading: Vec<(String, Vec<String>)>,
    /// Each known section: its index in the outline, its heading line and its lines.
    sections: Vec<(usize, String, Vec<String>)>,
}

/// The `lines` of a body sorted to the places of `outline` ([`Sorted`]); what they break goes
/// to `misfits`.
fn sort(outline: &Outline, lines: Vec<Line>, misfits: &mut Vec<String>) -> Sorted {
    let keys: Vec<String> = outline
        .headings
        .iter()
        .map(|line| {
            heading_of(line)
                .map(|title| key(&title))
                .unwrap_or_default()
        })
        .collect();
    let mut preamble: Vec<String> = Vec::new();
    let mut leading: Vec<(String, Vec<String>)> = Vec::new();
    let mut sections: Vec<(usize, String, Vec<String>)> = Vec::new();
    // Where the next line goes.
    let mut current = Place::Preamble;
    for line in lines {
        let text = match line.heading.as_deref() {
            None => line.raw,
            Some(title) => {
                let Some(at) = keys.iter().position(|known| *known == key(title)) else {
                    if sections.is_empty() && !is_jarvis_heading(title) {
                        leading.push((line.raw.trim().to_owned(), Vec::new()));
                        current = Place::Leading(leading.len() - 1);
                        continue;
                    }
                    let mut why = format!("the heading '{title}' is not in the template");
                    if !sections.is_empty() && !is_jarvis_heading(title) {
                        why.push_str(
                            " and comes after its first heading: a section of your own goes \
                             before the template's first heading",
                        );
                    }
                    misfits.push(why);
                    place(
                        &mut preamble,
                        &mut leading,
                        &mut sections,
                        current,
                        format!("**{title}**"),
                    );
                    continue;
                };
                if let Some(found) = sections.iter().position(|(index, ..)| *index == at) {
                    misfits.push(format!("the heading '{title}' is there twice"));
                    current = Place::Section(found);
                } else {
                    // The template's own heading line: its level and its words.
                    let heading = outline.headings.get(at).cloned().unwrap_or(line.raw);
                    sections.push((at, heading, Vec::new()));
                    current = Place::Section(sections.len() - 1);
                }
                continue;
            }
        };
        place(&mut preamble, &mut leading, &mut sections, current, text);
    }
    Sorted {
        preamble,
        leading,
        sections,
    }
}

/// Where the next line of the body goes ([`fit`]).
#[derive(Debug, Clone, Copy)]
enum Place {
    /// The text before the body's first heading.
    Preamble,
    /// The section in front of the template's first heading at this index of `leading`.
    Leading(usize),
    /// The section of the template's at this index of `sections`.
    Section(usize),
}

/// `text` onto the lines of the place `at`.
fn place(
    preamble: &mut Vec<String>,
    leading: &mut [(String, Vec<String>)],
    sections: &mut [(usize, String, Vec<String>)],
    at: Place,
    text: String,
) {
    let lines = match at {
        Place::Preamble => None,
        Place::Leading(at) => leading.get_mut(at).map(|(_, lines)| lines),
        Place::Section(at) => sections.get_mut(at).map(|(_, _, lines)| lines),
    };
    match lines {
        Some(lines) => lines.push(text),
        None => preamble.push(text),
    }
}

/// Whether a heading's `title` is one Jarvis writes itself (the QA results, the review notes):
/// never a section of the body's own.
fn is_jarvis_heading(title: &str) -> bool {
    [MANUAL_QA, REVIEW_NOTES]
        .iter()
        .any(|jarvis| key(jarvis) == key(title))
}

/// Whether a heading's `title` says what was tested, not how to test ("How this was tested",
/// "How has this been tested?"): the word `tested`, in any case.
fn is_tested_heading(title: &str) -> bool {
    words(title).iter().any(|word| word == "tested")
}

/// One line of a Markdown text: as written, its text with HTML comments left out, whether that
/// text shows (outside a fenced code block, not blank), and the title of its ATX heading.
#[derive(Debug)]
struct Line {
    raw: String,
    text: String,
    visible: bool,
    heading: Option<String>,
}

/// The lines of `text` ([`Line`]).
fn read_lines(text: &str) -> Vec<Line> {
    let mut lines = Vec::new();
    let mut fence: Option<String> = None;
    let mut in_comment = false;
    for raw in text.lines() {
        let trimmed = raw.trim_start();
        if fence.is_none() && !in_comment {
            if let Some(mark) = fence_mark(trimmed) {
                fence = Some(mark);
                lines.push(Line {
                    raw: raw.to_owned(),
                    text: String::new(),
                    visible: false,
                    heading: None,
                });
                continue;
            }
        } else if let Some(mark) = fence.as_deref() {
            if trimmed.starts_with(mark) && trimmed.trim_end().chars().all(|c| mark.starts_with(c))
            {
                fence = None;
            }
            lines.push(Line {
                raw: raw.to_owned(),
                text: String::new(),
                visible: false,
                heading: None,
            });
            continue;
        }
        let (shown, still) = without_comments(raw, in_comment);
        in_comment = still;
        let visible = !shown.trim().is_empty();
        let heading = heading_of(&shown);
        lines.push(Line {
            raw: raw.to_owned(),
            text: shown,
            visible,
            heading,
        });
    }
    lines
}

/// The fence a line opens: three or more backticks or tildes at its start.
fn fence_mark(trimmed: &str) -> Option<String> {
    ['`', '~'].into_iter().find_map(|c| {
        let n = trimmed.chars().take_while(|&x| x == c).count();
        (n >= 3).then(|| c.to_string().repeat(n))
    })
}

/// `raw` with its HTML comments left out, `open` when a comment is open before it; and whether
/// one is open after it.
fn without_comments(raw: &str, open: bool) -> (String, bool) {
    let mut shown = String::new();
    let mut rest = raw;
    let mut open = open;
    loop {
        if open {
            match rest.find("-->") {
                Some(end) => {
                    rest = &rest[end + 3..];
                    open = false;
                }
                None => return (shown, true),
            }
        } else {
            let Some(start) = rest.find("<!--") else {
                shown.push_str(rest);
                return (shown, false);
            };
            shown.push_str(&rest[..start]);
            rest = &rest[start + 4..];
            open = true;
        }
    }
}

/// The title of the ATX heading `line` is (`## Test plan` → `Test plan`): up to three spaces,
/// one to six `#`, a space, the title, its closing `#`s left out.
fn heading_of(line: &str) -> Option<String> {
    let indent = line.len() - line.trim_start_matches(' ').len();
    if indent > 3 {
        return None;
    }
    let rest = line.trim_start_matches(' ');
    let level = rest.chars().take_while(|&c| c == '#').count();
    if !(1..=6).contains(&level) {
        return None;
    }
    let after = &rest[level..];
    if !after.is_empty() && !after.starts_with([' ', '\t']) {
        return None;
    }
    let title = after.trim().trim_end_matches('#').trim();
    (!title.is_empty()).then(|| title.to_owned())
}

/// Whether `text` is a thematic break: three or more of one of `-`, `*`, `_`, spaces between.
fn is_break(text: &str) -> bool {
    let marks: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    marks.len() >= 3
        && ['-', '*', '_']
            .into_iter()
            .any(|mark| marks.chars().all(|c| c == mark))
}

/// The lowercase words of `title`, letters and digits only.
fn words(title: &str) -> Vec<String> {
    title
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
        .collect()
}

/// How a heading's title is compared: its words, one space between.
fn key(title: &str) -> String {
    words(title).join(" ")
}

/// Takes the `footer` out of `lines` (its last line, the footer line, and the thematic break
/// directly above it); whether the body held it. A footer line with text after it is a
/// misfit.
fn take_footer(footer_lines: &[String], lines: &mut Vec<Line>, misfits: &mut Vec<String>) -> bool {
    let Some(footer) = footer_lines.last() else {
        return false;
    };
    let Some(at) = lines
        .iter()
        .rposition(|line| line.visible && line.text.trim() == footer)
    else {
        return false;
    };
    if lines[at + 1..]
        .iter()
        .any(|line| !line.raw.trim().is_empty())
    {
        misfits.push("the footer line is not the last line".to_owned());
    }
    let start = if footer_lines.len() > 1 {
        lines[..at]
            .iter()
            .rposition(|line| !line.raw.trim().is_empty())
            .filter(|&above| is_break(&lines[above].text))
            .unwrap_or(at)
    } else {
        at
    };
    lines.drain(start..=at);
    // One blank line where the footer was, not two.
    let blank = |line: Option<&Line>| line.is_some_and(|line| line.raw.trim().is_empty());
    if start > 0 && blank(lines.get(start - 1)) && blank(lines.get(start)) {
        lines.remove(start);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEMPLATE: &str = "## Summary\n\n<!-- What changed, and why. -->\n\n## Test plan\n\n\
                            <!-- How you tested it. -->\n\n## Notes\n\n---\nMade with care.";

    /// A template with no footer.
    const PLAIN: &str = "## Summary\n\n## Test plan\n\n## Notes";

    #[test]
    fn a_footer_the_body_left_out_is_put_back_when_a_break_marks_it() {
        let body = "## Summary\n\nIt sorts.";

        let fitted = fit(&outline(TEMPLATE), None, body, Some("Closes #15"), &[]);
        assert_eq!(
            fitted.body,
            "## Summary\n\nIt sorts.\n\nCloses #15\n\n---\nMade with care."
        );
        assert_eq!(fitted.misfits, ["the footer line is missing"]);

        // A last line with no break above it may be a checklist's: not put back.
        let checklist = outline("## Summary\n\n## Checklist\n\n- [ ] Tests pass");
        let fitted = fit(&checklist, None, "## Summary\n\nIt sorts.", None, &[]);
        assert_eq!(fitted.body, "## Summary\n\nIt sorts.");
        assert_eq!(fitted.misfits, ["the footer line is missing"]);
    }

    #[test]
    fn the_outline_reads_the_headings_the_test_section_and_the_footer() {
        let read = outline(TEMPLATE);

        assert_eq!(read.headings, ["## Summary", "## Test plan", "## Notes"]);
        assert_eq!(read.test, Some(1));
        assert_eq!(read.footer, ["---", "Made with care."]);
    }

    #[test]
    fn a_heading_in_a_code_fence_or_a_comment_is_no_heading() {
        let read = outline(
            "## Summary\n\n```bash\n# run tests\n```\n\n<!--\n## Testing\n-->\n\n## How to test\n",
        );

        assert_eq!(read.headings, ["## Summary", "## How to test"]);
        assert_eq!(read.test, Some(1));
        assert!(read.footer.is_empty(), "{:?}", read.footer);
    }

    #[test]
    fn a_test_section_is_named_by_a_test_a_qa_or_a_verification() {
        for title in [
            "Test plan",
            "How has this been tested?",
            "QA",
            "Verification",
            "Testing",
        ] {
            assert!(is_test_heading(title), "{title}");
        }
        for title in ["Summary", "Contest rules", "Notes"] {
            assert!(!is_test_heading(title), "{title}");
        }
    }

    #[test]
    fn the_qa_and_the_notes_go_to_the_test_section_with_no_heading() {
        let body = "## Summary\n\nIt sorts.\n\n## Test plan\n\nUnit tests.\n\n## Notes\n\nNone.\n\n\
                    ---\nMade with care.";
        let fitted = fit(
            &outline(TEMPLATE),
            None,
            body,
            Some("Closes #15"),
            &[
                Addition {
                    title: "Manual QA",
                    text: "- QA1 Sorts: PASS",
                },
                Addition {
                    title: "Review notes",
                    text: "- Minor `a.rs:3` (claude): a long name. Why it stays: it is the API.",
                },
            ],
        );

        assert_eq!(
            fitted.body,
            "## Summary\n\nIt sorts.\n\n## Test plan\n\nUnit tests.\n\n**Manual QA**\n\n\
             - QA1 Sorts: PASS\n\n**Review notes**\n\n- Minor `a.rs:3` (claude): a long name. \
             Why it stays: it is the API.\n\n## Notes\n\nNone.\n\nCloses #15\n\n---\nMade with care."
        );
        assert!(fitted.misfits.is_empty(), "{:?}", fitted.misfits);
    }

    #[test]
    fn the_footer_stays_last_when_the_test_section_is_last() {
        let template = "## Summary\n\n## Testing\n\nMade with care.";
        let body = "## Summary\n\nIt sorts.\n\n## Testing\n\nUnit tests.\n\nMade with care.";
        let fitted = fit(
            &outline(template),
            None,
            body,
            Some("Closes #15"),
            &[Addition {
                title: "Manual QA",
                text: "- QA1 Sorts: PASS",
            }],
        );

        assert_eq!(
            fitted.body,
            "## Summary\n\nIt sorts.\n\n## Testing\n\nUnit tests.\n\n**Manual QA**\n\n\
             - QA1 Sorts: PASS\n\nCloses #15\n\nMade with care."
        );
    }

    #[test]
    fn the_headings_go_in_the_templates_order_and_an_unknown_one_is_bold() {
        let body = "## Test plan\n\nUnit tests.\n\n## Summary\n\nIt sorts.\n\n### Why\n\nSpeed.";
        let fitted = fit(&outline(PLAIN), None, body, None, &[]);

        assert_eq!(
            fitted.body,
            "## Summary\n\nIt sorts.\n\n**Why**\n\nSpeed.\n\n## Test plan\n\nUnit tests."
        );
        assert_eq!(
            fitted.misfits,
            [
                "the heading 'Why' is not in the template and comes after its first heading: a \
                 section of your own goes before the template's first heading",
                "the headings are not in the template's order"
            ]
        );
    }

    #[test]
    fn text_after_the_footer_moves_above_it() {
        let body = "## Summary\n\nIt sorts.\n\n---\nMade with care.\n\nCloses #15";
        let fitted = fit(&outline(TEMPLATE), None, body, None, &[]);

        assert_eq!(
            fitted.body,
            "## Summary\n\nIt sorts.\n\nCloses #15\n\n---\nMade with care."
        );
        assert_eq!(fitted.misfits, ["the footer line is not the last line"]);
    }

    #[test]
    fn a_missing_test_section_is_made_from_the_template() {
        let body = "## Summary\n\nIt sorts.\n\n## Notes\n\nNone.";
        let fitted = fit(
            &outline(PLAIN),
            None,
            body,
            None,
            &[Addition {
                title: "Manual QA",
                text: "- QA1 Sorts: PASS",
            }],
        );

        assert_eq!(
            fitted.body,
            "## Summary\n\nIt sorts.\n\n## Test plan\n\n**Manual QA**\n\n- QA1 Sorts: PASS\n\n\
             ## Notes\n\nNone."
        );
        assert!(fitted.misfits.is_empty(), "{:?}", fitted.misfits);
    }

    /// A template whose first heading is not the summary: the repository's PR rules put its own
    /// sections in front of it.
    const CHECKLIST: &str = "## Checklist\n\n- [ ] Tests pass\n\n## Test plan\n\n## Notes";

    #[test]
    fn the_sections_the_body_has_in_front_of_the_templates_headings_stay() {
        let body = "## Summary\n\nIt sorts.\n\n## How to test\n\nOpen the list.\n\n\
                    ## Checklist\n\n- [ ] Tests pass\n\n## Test plan\n\nUnit tests.";
        let fitted = fit(&outline(CHECKLIST), None, body, Some("Closes #15"), &[]);

        assert_eq!(
            fitted.body,
            "## Summary\n\nIt sorts.\n\n## How to test\n\nOpen the list.\n\n## Checklist\n\n\
             - [ ] Tests pass\n\n## Test plan\n\nUnit tests.\n\nCloses #15"
        );
        assert!(fitted.misfits.is_empty(), "{:?}", fitted.misfits);
    }

    #[test]
    fn a_summary_with_no_template_heading_after_it_stays_a_heading() {
        let fitted = fit(
            &outline(CHECKLIST),
            None,
            "## Summary\n\nIt sorts.",
            None,
            &[],
        );

        assert_eq!(fitted.body, "## Summary\n\nIt sorts.");
        assert!(fitted.misfits.is_empty(), "{:?}", fitted.misfits);
    }

    #[test]
    fn the_qa_and_the_notes_go_under_how_this_was_tested_when_the_body_has_it() {
        let body = "## Summary\n\nIt sorts.\n\n## How to test\n\nOpen the list.\n\n\
                    ## How this was tested\n\n| Test | Result |\n\n## Checklist\n\n- [ ] x\n\n\
                    ## Test plan\n\nUnit tests.";
        let fitted = fit(
            &outline(CHECKLIST),
            None,
            body,
            None,
            &[Addition {
                title: "Manual QA",
                text: "- QA1 Sorts: PASS",
            }],
        );

        assert_eq!(
            fitted.body,
            "## Summary\n\nIt sorts.\n\n## How to test\n\nOpen the list.\n\n\
             ## How this was tested\n\n| Test | Result |\n\n**Manual QA**\n\n- QA1 Sorts: PASS\n\n\
             ## Checklist\n\n- [ ] x\n\n## Test plan\n\nUnit tests."
        );
        assert!(fitted.misfits.is_empty(), "{:?}", fitted.misfits);
    }

    #[test]
    fn a_how_to_test_section_in_front_is_not_where_the_qa_goes() {
        let body = "## How to test\n\nOpen the list.\n\n## Checklist\n\n- [ ] x";
        let fitted = fit(
            &outline(CHECKLIST),
            None,
            body,
            None,
            &[Addition {
                title: "Manual QA",
                text: "- QA1 Sorts: PASS",
            }],
        );

        assert_eq!(
            fitted.body,
            "## How to test\n\nOpen the list.\n\n## Checklist\n\n- [ ] x\n\n## Test plan\n\n\
             **Manual QA**\n\n- QA1 Sorts: PASS"
        );
    }

    #[test]
    fn a_heading_jarvis_writes_itself_is_never_a_section_in_front() {
        let body = "## Manual QA\n\n- QA1 Sorts: PASS\n\n## Summary\n\nIt sorts.";
        let fitted = fit(&outline(CHECKLIST), None, body, None, &[]);

        assert_eq!(
            fitted.body,
            "**Manual QA**\n\n- QA1 Sorts: PASS\n\n## Summary\n\nIt sorts."
        );
        assert_eq!(
            fitted.misfits,
            ["the heading 'Manual QA' is not in the template"]
        );
    }

    #[test]
    fn a_heading_after_the_first_template_heading_is_bold_and_the_ask_says_where_it_goes() {
        let body = "## Checklist\n\n- [ ] x\n\n## Summary\n\nIt sorts.";
        let fitted = fit(&outline(CHECKLIST), None, body, None, &[]);

        assert_eq!(
            fitted.body,
            "## Checklist\n\n- [ ] x\n\n**Summary**\n\nIt sorts."
        );
        assert_eq!(
            fitted.misfits,
            [
                "the heading 'Summary' is not in the template and comes after its first heading: \
              a section of your own goes before the template's first heading",
                NO_SUMMARY
            ]
        );
    }

    #[test]
    fn with_no_test_section_the_additions_go_above_the_footer() {
        let template = "## Summary\n\n## Notes\n\nMade with care.";
        let body = "## Summary\n\nIt sorts.\n\nMade with care.";
        let fitted = fit(
            &outline(template),
            None,
            body,
            None,
            &[Addition {
                title: "Review notes",
                text: "- Minor `a.rs:3` (claude): a long name. Why it stays: it is the API.",
            }],
        );

        assert_eq!(
            fitted.body,
            "## Summary\n\nIt sorts.\n\n**Review notes**\n\n- Minor `a.rs:3` (claude): a long \
             name. Why it stays: it is the API.\n\nMade with care."
        );
    }

    #[test]
    fn a_heading_in_the_bodys_code_fence_stays_as_it_is() {
        let body = "## Summary\n\nRun:\n\n```bash\n# run tests\nnpm test\n```";
        let fitted = fit(&outline(PLAIN), None, body, None, &[]);

        assert_eq!(fitted.body, body);
        assert!(fitted.misfits.is_empty(), "{:?}", fitted.misfits);
    }

    // --- Issue #130: the Setup's footer line and the summary above the template ---

    #[test]
    fn the_setups_footer_line_replaces_the_templates_and_is_put_back_when_left_out() {
        let fitted = fit(
            &outline(TEMPLATE),
            Some("Signed by the team."),
            "## Summary\n\nIt sorts.",
            Some("Closes #15"),
            &[],
        );

        assert_eq!(
            fitted.body,
            "## Summary\n\nIt sorts.\n\nCloses #15\n\n---\nSigned by the team."
        );
        assert_eq!(
            fitted.misfits,
            ["the footer line 'Signed by the team.' is missing"]
        );
    }

    #[test]
    fn a_body_that_ends_with_the_setups_footer_line_fits() {
        let body = "## Summary\n\nIt sorts.\n\n## Checklist\n\n- [ ] x\n\nSigned by the team.";

        let fitted = fit(
            &outline(CHECKLIST),
            Some("Signed by the team."),
            body,
            Some("Closes #15"),
            &[],
        );

        assert_eq!(
            fitted.body,
            "## Summary\n\nIt sorts.\n\n## Checklist\n\n- [ ] x\n\nCloses #15\n\n\
             Signed by the team."
        );
        assert!(fitted.misfits.is_empty(), "{:?}", fitted.misfits);
    }

    #[test]
    fn a_body_with_no_summary_above_the_first_template_heading_is_a_misfit() {
        let fitted = fit(
            &outline(CHECKLIST),
            None,
            "## Checklist\n\n- [ ] x",
            None,
            &[],
        );

        assert_eq!(fitted.body, "## Checklist\n\n- [ ] x");
        assert_eq!(fitted.misfits, [NO_SUMMARY]);
    }

    #[test]
    fn a_section_in_front_with_only_a_comment_is_no_summary() {
        let body = "## Summary\n\n<!-- What and why. -->\n\n## Checklist\n\n- [ ] x";

        let fitted = fit(&outline(CHECKLIST), None, body, None, &[]);

        assert_eq!(fitted.misfits, [NO_SUMMARY]);
    }

    #[test]
    fn a_paragraph_above_the_first_template_heading_is_a_summary() {
        let body = "It sorts the list by name.\n\n## Checklist\n\n- [ ] x";

        let fitted = fit(&outline(CHECKLIST), None, body, None, &[]);

        assert!(fitted.misfits.is_empty(), "{:?}", fitted.misfits);
    }

    #[test]
    fn a_templates_own_summary_section_with_text_is_the_summary() {
        let fitted = fit(&outline(PLAIN), None, "## Summary\n\nIt sorts.", None, &[]);
        assert!(fitted.misfits.is_empty(), "{:?}", fitted.misfits);

        let fitted = fit(
            &outline(PLAIN),
            None,
            "## Test plan\n\nUnit tests.",
            None,
            &[],
        );
        assert_eq!(fitted.misfits, [NO_SUMMARY]);
    }
}
