//! The words user-flow P3 deleted stay deleted (Task 9): a scan of `engine/src` and of
//! `fixtures/hud-lines.json` for the caps (`maxRatings`, `maxStarts`), the stored wakes
//! (`next wake`, `last wake`), the Run's stop (`Stop run`) and, in user text (a string literal
//! or a HUD line), the Run itself (`the Run`; in the shipped code, outside a test module, also
//! `The Run`, `this Run` and `a Run`): the workspace and its batches replaced it.
//!
//! Two places keep an old word on purpose: the store's migration of schema 7
//! (`store/mod.rs`), which reads and drops the caps and the wakes of an old store, and the
//! words an old store holds on its docs and Questions, which a rule still compares
//! ([`SCHEMA_7_WORDS`]).

use std::path::{Path, PathBuf};

/// The words no file of `engine/src` names (but the store's migration), in any case.
const DELETED: [&str; 9] = [
    "maxratings",
    "maxstarts",
    "max_ratings",
    "max_starts",
    "nextwake",
    "lastwake",
    "next wake",
    "last wake",
    "stop run",
];

/// The noun the workspace and its batches replaced, as user text names it.
const THE_RUN: &str = "the Run";

/// The same noun as the shipped code's other user text may name it (Task 9 fix round 1). Test
/// literals ("a new Run", panic texts) are left to the sweep of the test names.
const A_RUN: [&str; 4] = ["the Run", "The Run", "this Run", "a Run"];

/// The words a store of schema 7 holds on its taken docs and its Questions, which a rule still
/// compares, each with the file that compares it.
const SCHEMA_7_WORDS: [(&str, &str); 3] = [
    ("domain/answers.rs", "the Run is stopped"),
    ("domain/start_card.rs", "left out; the Run goes on"),
    (
        "domain/umbrella.rs",
        "every child is closed and this Run merged none of them",
    ),
];

/// The shipped part of the Rust source `text`: up to its inline test module (`#[cfg(test)]`,
/// other attributes, then `mod <name> {`); none for a file in a `tests` folder.
fn shipped(name: &str, text: &str) -> String {
    if name.split('/').any(|part| part == "tests") {
        return String::new();
    }
    let lines: Vec<&str> = text.lines().collect();
    let end = (0..lines.len())
        .find(|&at| {
            lines[at].trim() == "#[cfg(test)]"
                && lines[at + 1..]
                    .iter()
                    .find(|line| !line.trim_start().starts_with("#["))
                    .is_some_and(|line| {
                        let line = line.trim();
                        line.starts_with("mod ") && line.ends_with('{')
                    })
        })
        .unwrap_or(lines.len());
    lines[..end].join("\n")
}

fn sources(dir: &Path, found: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            sources(&path, found);
        } else {
            found.push(path);
        }
    }
}

/// Whether `text` names `word` as a word of its own: no letter or digit right after it.
fn names(text: &str, word: &str) -> bool {
    text.match_indices(word).any(|(at, _)| {
        !text[at + word.len()..]
            .chars()
            .next()
            .is_some_and(char::is_alphanumeric)
    })
}

/// The string literals of the Rust source `text`, comments left out: plain, byte and raw
/// strings; a char literal and a lifetime are skipped.
fn string_literals(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut found = Vec::new();
    let mut at = 0;
    while at < chars.len() {
        match chars[at] {
            '/' if chars.get(at + 1) == Some(&'/') => {
                while at < chars.len() && chars[at] != '\n' {
                    at += 1;
                }
            }
            '/' if chars.get(at + 1) == Some(&'*') => {
                at += 2;
                while at + 1 < chars.len() && !(chars[at] == '*' && chars[at + 1] == '/') {
                    at += 1;
                }
                at += 2;
            }
            'r' if matches!(chars.get(at + 1), Some('"' | '#'))
                && (at == 0 || !(chars[at - 1].is_alphanumeric() || chars[at - 1] == '_')) =>
            {
                let hashes = chars[at + 1..].iter().take_while(|&&c| c == '#').count();
                let open = at + 1 + hashes;
                if chars.get(open) != Some(&'"') {
                    at += 1;
                    continue;
                }
                let close: String = std::iter::once('"')
                    .chain(std::iter::repeat_n('#', hashes))
                    .collect();
                let rest: String = chars[open + 1..].iter().collect();
                let end = rest.find(&close).unwrap_or(rest.len());
                found.push(rest[..end].to_owned());
                at = open + 1 + rest[..end].chars().count() + close.chars().count();
            }
            '"' => {
                let mut literal = String::new();
                at += 1;
                while at < chars.len() && chars[at] != '"' {
                    if chars[at] == '\\' {
                        at += 1;
                    }
                    if let Some(&c) = chars.get(at) {
                        literal.push(c);
                    }
                    at += 1;
                }
                found.push(literal);
                at += 1;
            }
            '\'' if chars.get(at + 1) == Some(&'\\') => {
                at += 2;
                while at < chars.len() && chars[at] != '\'' {
                    at += 1;
                }
                at += 1;
            }
            '\'' if chars.get(at + 2) == Some(&'\'') => at += 3,
            _ => at += 1,
        }
    }
    found
}

#[test]
fn the_scanner_reads_string_literals_and_leaves_comments_out() {
    let text = "// \"in a comment\"\nlet a = \"one \\\"two\\\"\"; /* \"x\" */ let b = r#\"raw \"q\"\"#;\nlet c = '\"'; fn f<'a>() -> &'a str { \"three\" }";
    assert_eq!(
        string_literals(text),
        ["one \"two\"", "raw \"q\"", "three"].map(str::to_owned)
    );
    assert!(names("the Run's", THE_RUN) && names("the Run.", THE_RUN));
    assert!(!names("the Runner", THE_RUN));
    let file =
        "const A: &str = \"a Run\";\n#[cfg(test)]\n#[expect(x)]\nmod tests {\n  \"this Run\"\n}";
    assert_eq!(string_literals(&shipped("domain/x.rs", file)), ["a Run"]);
    assert_eq!(shipped("domain/rules/tests/x.rs", file), "");
}

/// Task 9: no deleted word left in the engine's source or the HUD's lines.
#[test]
fn no_run_scope_cap_or_wake_words_remain() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let src = root.join("src");
    let mut files = Vec::new();
    sources(&src, &mut files);
    let mut left = Vec::new();
    for file in files {
        let name = file
            .strip_prefix(&src)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        if name == "deleted_words.rs" {
            continue;
        }
        let text = std::fs::read_to_string(&file).unwrap();
        if name != "store/mod.rs" {
            for (index, line) in text.lines().enumerate() {
                let lower = line.to_lowercase();
                for word in DELETED {
                    if names(&lower, word) {
                        left.push(format!("{name}:{}: {word}", index + 1));
                    }
                }
            }
        }
        if file.extension().is_some_and(|extension| extension == "rs") {
            for literal in string_literals(&text) {
                let kept = SCHEMA_7_WORDS.contains(&(name.as_str(), literal.as_str()));
                if !kept && names(&literal, THE_RUN) {
                    left.push(format!("{name}: \"{literal}\""));
                }
            }
            for literal in string_literals(&shipped(&name, &text)) {
                let kept = SCHEMA_7_WORDS.contains(&(name.as_str(), literal.as_str()));
                if !kept && A_RUN.iter().any(|word| names(&literal, word)) {
                    left.push(format!("{name} (shipped): \"{literal}\""));
                }
            }
        }
    }
    let lines = std::fs::read_to_string(root.join("../fixtures/hud-lines.json")).unwrap();
    let lines: serde_json::Map<String, serde_json::Value> = serde_json::from_str(&lines).unwrap();
    for (key, line) in &lines {
        let line = line.as_str().unwrap_or_default();
        let lower = line.to_lowercase();
        let deleted = DELETED.iter().any(|word| names(&lower, word));
        if deleted || names(line, THE_RUN) {
            left.push(format!("hud-lines.json {key}: {line}"));
        }
    }
    assert_eq!(left, Vec::<String>::new(), "a deleted word is left");
}
