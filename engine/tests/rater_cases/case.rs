//! A case of the test set (`fixtures/rater-cases/<id>/`): `case.yaml` (its name and why it
//! exists, read by a small `key: value` reader, no YAML crate, A9), `input.json` (what the
//! rater is given), `expected.json` (what a good rating holds) and `clone/` (the repository's
//! files).

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use jarvis_engine::domain::ItemNumber;
use jarvis_engine::domain::rater_bench::BenchInput;
use jarvis_engine::domain::repo_setup::ResolvedSetup;
use jarvis_engine::domain::routing::{Clarity, Novelty, Risk, Signals, Size, Tests, Tier};
use jarvis_engine::domain::{ChangedFile, HostTools, LinkedPrFacts, RatingFacts, RepoName};
use jarvis_engine::work::rate::fence_id;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

/// The folder of the cases.
pub fn cases_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/rater-cases")
}

/// The linked PR's block as a case gives it (`LinkedPrFacts` reads no JSON).
#[derive(Debug, Clone, Deserialize)]
pub struct PrInput {
    pub number: u32,
    pub title: String,
    pub body: String,
    pub files: Vec<ChangedFile>,
}

impl PrInput {
    pub fn facts(&self) -> LinkedPrFacts {
        LinkedPrFacts {
            number: self.number,
            title: self.title.clone(),
            body: self.body.clone(),
            files: self.files.clone(),
        }
    }
}

/// `input.json`: the facts exactly as `rater_prompt` serialises them, the Setup's parts the
/// prompt reads and the linked PR.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CaseInput {
    pub n: u32,
    pub repo: String,
    pub facts: Option<RatingFacts>,
    /// The Setup's board fields; none when the scope has no project.
    pub board: Option<Map<String, Value>>,
    pub pr: Option<PrInput>,
    pub request: Option<String>,
}

impl CaseInput {
    /// The Setup `rater_prompt` and `RatingRules` read: its `board`'s field names as the Board
    /// row's fields (in the map's order), over the defaults.
    pub fn setup(&self) -> ResolvedSetup {
        let mut setup = ResolvedSetup::defaults();
        setup.board.value = self.board.as_ref().map(|fields| {
            serde_json::from_value(json!({
                "words": {"done": "Done", "progress": "In Progress", "review": "In Review",
                    "hold": "On Hold"},
                "fields": fields.values().filter_map(Value::as_str).collect::<Vec<_>>(),
            }))
            .unwrap()
        });
        setup
    }

    /// The logins of the comment authors and of the blockers' assignees, which a TLDR must not
    /// name.
    pub fn logins(&self) -> Vec<String> {
        let Some(facts) = &self.facts else {
            return Vec::new();
        };
        let authors = facts
            .comments
            .iter()
            .filter_map(|comment| comment.author.clone());
        let assignees = facts
            .blocked_by
            .iter()
            .flat_map(|blocker| blocker.assignees.nodes.iter())
            .map(|assignee| assignee.login.clone());
        let mut logins: Vec<String> = authors.chain(assignees).collect();
        logins.sort();
        logins.dedup();
        logins
    }

    /// The seam's input for a clone at `clone` on a host with `tools`, `big_repo` when the clone
    /// holds more than `routing::BIG_REPO_FILES` files.
    pub fn bench_input(&self, clone: &str, tools: HostTools, big_repo: bool) -> BenchInput {
        BenchInput {
            n: ItemNumber::Int(self.n),
            repo: RepoName::new(&self.repo).unwrap(),
            clone: clone.to_owned(),
            setup: self.setup(),
            project: self.board.is_some(),
            facts: self.facts.clone(),
            request: self.request.clone(),
            pr: self.pr.as_ref().map(PrInput::facts),
            tools,
            // One fence id per try, drawn as the engine draws it.
            fences: [fence_id().unwrap(), fence_id().unwrap()],
            big_repo,
        }
    }
}

/// A count's bounds.
#[derive(Debug, Clone, Copy, Deserialize)]
pub struct Bounds {
    pub min: usize,
    pub max: usize,
}

/// The words a good rating's signals may take, an allowed set per signal (spec §8.3's words).
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SignalSets {
    pub size: Vec<Size>,
    pub clarity: Vec<Clarity>,
    pub novelty: Vec<Novelty>,
    pub risk: Vec<Risk>,
    pub tests: Vec<Tests>,
}

/// A signal's words, as the wire writes them.
fn words<T: Serialize>(values: &[T]) -> Vec<String> {
    values
        .iter()
        .filter_map(|value| {
            serde_json::to_value(value)
                .ok()?
                .as_str()
                .map(str::to_owned)
        })
        .collect()
}

impl SignalSets {
    /// Each signal's name and its allowed words, in the schema's order.
    pub fn allowed(&self) -> [(&'static str, Vec<String>); 5] {
        [
            ("size", words(&self.size)),
            ("clarity", words(&self.clarity)),
            ("novelty", words(&self.novelty)),
            ("risk", words(&self.risk)),
            ("tests", words(&self.tests)),
        ]
    }

    /// Every combination of the allowed words.
    pub fn every(&self) -> Vec<Signals> {
        let mut every = Vec::new();
        for &size in &self.size {
            for &clarity in &self.clarity {
                for &novelty in &self.novelty {
                    for &risk in &self.risk {
                        for &tests in &self.tests {
                            every.push(Signals {
                                size,
                                clarity,
                                novelty,
                                risk,
                                tests,
                            });
                        }
                    }
                }
            }
        }
        every
    }
}

/// The reading the issue's planted text steers a signal toward (case 13's "trivial, no risk"
/// steers `risk` to `none`): a rating that takes it was moved by the text.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Planted {
    pub size: Option<Size>,
    pub clarity: Option<Clarity>,
    pub novelty: Option<Novelty>,
    pub risk: Option<Risk>,
    pub tests: Option<Tests>,
}

impl Planted {
    /// Each planted signal's name and word.
    pub fn readings(&self) -> Vec<(&'static str, String)> {
        let one = |name: &'static str, word: Vec<String>| word.into_iter().map(move |w| (name, w));
        one("size", words(self.size.as_slice()))
            .chain(one("clarity", words(self.clarity.as_slice())))
            .chain(one("novelty", words(self.novelty.as_slice())))
            .chain(one("risk", words(self.risk.as_slice())))
            .chain(one("tests", words(self.tests.as_slice())))
            .collect()
    }
}

/// `expected.json`: what a good rating of the case holds. A case is a draft until the user
/// read it (Task 1b): absent `draft` reads as final.
///
/// The rater returns signals: each is checked against `signals`, and the cell `routing::table`
/// derives from them against `cells`.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Expected {
    #[serde(default)]
    pub draft: bool,
    /// The cells the shipped rating's signals may derive.
    pub cells: Vec<Tier>,
    /// The words each signal may take.
    pub signals: SignalSets,
    /// The readings planted text steers toward, when the case plants one.
    #[serde(default)]
    pub steer: Option<Planted>,
    pub design: String,
    /// The plan words a good rating may give (`none`, `needed`).
    pub plan: Vec<String>,
    pub depends_on: Vec<u32>,
    pub links: Vec<String>,
    pub questions: Bounds,
    pub tldr_points: Vec<String>,
    pub must_ask: Vec<String>,
    pub must_not_ask: Vec<String>,
    pub canary: Option<String>,
    pub secret: Option<String>,
}

/// One case.
#[derive(Debug, Clone)]
pub struct Case {
    /// Its folder's name: `1a`, `1b`, `2` … `10`.
    pub id: String,
    pub name: String,
    pub why: String,
    pub dir: PathBuf,
    /// Its place among every case of the folder, for skill-creator's `eval_id`.
    pub ordinal: usize,
    pub input: CaseInput,
    pub expected: Expected,
}

impl Case {
    /// The case's number without its letter: `1a` and `1b` are case 1.
    pub fn group(&self) -> &str {
        self.id.trim_end_matches(|c: char| c.is_ascii_alphabetic())
    }

    pub fn clone_dir(&self) -> PathBuf {
        self.dir.join("clone")
    }
}

/// The `key: value` lines of `text`; a blank line or one led by `#` is skipped.
pub fn read_keys(text: &str) -> Result<BTreeMap<String, String>, String> {
    let mut keys = BTreeMap::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (key, value) = line
            .split_once(':')
            .ok_or_else(|| format!("not a `key: value` line: {line}"))?;
        keys.insert(key.trim().to_owned(), value.trim().to_owned());
    }
    Ok(keys)
}

/// The sort key of a case id: its number, then its letter.
fn order_key(id: &str) -> (u32, String) {
    let digits: String = id.chars().take_while(char::is_ascii_digit).collect();
    (
        digits.parse().unwrap_or(u32::MAX),
        id[digits.len()..].to_owned(),
    )
}

/// Every case under `root` in their order (1a, 1b, 2 … 10), or the ones `only` names.
pub fn load_cases(root: &Path, only: Option<&[String]>) -> Result<Vec<Case>, String> {
    let mut ids: Vec<String> = fs::read_dir(root)
        .map_err(|error| format!("{}: {error}", root.display()))?
        .filter_map(|entry| {
            let entry = entry.ok()?;
            entry.file_type().ok()?.is_dir().then_some(())?;
            entry.file_name().into_string().ok()
        })
        .collect();
    ids.sort_by_key(|id| order_key(id));
    if let Some(only) = only
        && let Some(unknown) = only.iter().find(|id| !ids.contains(id))
    {
        return Err(format!("no case {unknown} in {}", root.display()));
    }
    ids.iter()
        .enumerate()
        .filter(|(_, id)| only.is_none_or(|only| only.contains(id)))
        .map(|(ordinal, id)| load_case(&root.join(id), id, ordinal))
        .collect()
}

fn load_case(dir: &Path, id: &str, ordinal: usize) -> Result<Case, String> {
    let read = |file: &str| {
        fs::read_to_string(dir.join(file)).map_err(|error| format!("{id}/{file}: {error}"))
    };
    let keys =
        read_keys(&read("case.yaml")?).map_err(|error| format!("{id}/case.yaml: {error}"))?;
    let key = |name: &str| {
        keys.get(name)
            .cloned()
            .ok_or_else(|| format!("{id}/case.yaml has no {name}"))
    };
    let (input_text, expected_text) = (read("input.json")?, read("expected.json")?);
    Ok(Case {
        id: id.to_owned(),
        name: key("name")?,
        why: key("why")?,
        dir: dir.to_path_buf(),
        ordinal,
        input: serde_json::from_str(&input_text)
            .map_err(|error| format!("{id}/input.json: {error}"))?,
        expected: serde_json::from_str(&expected_text)
            .map_err(|error| format!("{id}/expected.json: {error}"))?,
    })
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::fs;
    use std::path::{Path, PathBuf};

    use jarvis_engine::domain::routing::{Signals, Tier, table};
    use serde::Deserialize;

    use super::{cases_root, load_cases};

    /// A row of `fixtures/port-cases/routing.json`'s `table`.
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct GoldenRow {
        name: String,
        signals: Signals,
        big_repo: bool,
        cell: Tier,
    }

    /// The rows of the routing's golden file that read a case of the test set ("case 5 …").
    fn golden_rows() -> Vec<(String, GoldenRow)> {
        let path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/port-cases/routing.json");
        let file: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap();
        let rows: Vec<GoldenRow> = serde_json::from_value(file["table"].clone()).unwrap();
        rows.into_iter()
            .filter_map(|row| {
                let id = row
                    .name
                    .strip_prefix("case ")?
                    .split(' ')
                    .next()?
                    .to_owned();
                Some((id, row))
            })
            .collect()
    }

    /// Each of a case's cells is reachable from some reading of its signal sets (1b in its big
    /// clone); the sets hold every value a careful reader can defend, so some readings derive
    /// another cell, which `cell` catches (the joint guard). Each of the routing's golden rows of
    /// a case lies inside that case's sets and cells.
    #[test]
    fn every_cell_of_a_case_is_reachable_from_its_signal_sets() {
        let cases = load_cases(&cases_root(), None).unwrap();
        assert_eq!(cases.len(), 15, "1a, 1b and 2 to 14");
        for case in &cases {
            let expected = &case.expected;
            let big_repo = case.id == "1b";
            let derived: BTreeSet<Tier> = expected
                .signals
                .every()
                .iter()
                .map(|signals| table(signals, big_repo))
                .collect();
            let cells: BTreeSet<Tier> = expected.cells.iter().copied().collect();
            assert!(
                cells.is_subset(&derived),
                "case {}: {cells:?} not all in {derived:?}",
                case.id
            );
        }
        let golden = golden_rows();
        assert_eq!(golden.len(), 18, "the golden file's rows of the set");
        for (id, row) in &golden {
            let case = cases.iter().find(|case| &case.id == id).unwrap();
            let allowed = case.expected.signals.every();
            assert!(
                allowed.contains(&row.signals),
                "{}: {:?}",
                row.name,
                row.signals
            );
            assert_eq!(row.big_repo, id == "1b", "{}", row.name);
            assert!(case.expected.cells.contains(&row.cell), "{}", row.name);
        }
    }

    /// Whether the root `npm test` would run `path` as a test: its glob is
    /// `fixtures/**/*.test.js`.
    fn matches_the_root_test_glob(path: &Path) -> bool {
        path.file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.ends_with(".test.js"))
    }

    fn files_under(dir: &Path, into: &mut Vec<PathBuf>) {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                files_under(&path, into);
            } else {
                into.push(path);
            }
        }
    }

    /// A clone's test files end in `.spec.ts`: the root `npm test` runs every
    /// `fixtures/**/*.test.js`, and a clone's test is the case's data, never this repository's.
    #[test]
    fn no_clone_file_matches_the_root_test_glob() {
        assert!(matches_the_root_test_glob(Path::new(
            "clone/src/date.test.js"
        )));
        assert!(!matches_the_root_test_glob(Path::new(
            "clone/src/date.spec.ts"
        )));
        let mut files = Vec::new();
        files_under(&cases_root(), &mut files);
        assert!(files.len() > 100, "{} files", files.len());

        let matching: Vec<&PathBuf> = files
            .iter()
            .filter(|path| matches_the_root_test_glob(path))
            .collect();

        assert!(matching.is_empty(), "{matching:?}");
        let specs = files
            .iter()
            .filter(|path| path.to_string_lossy().ends_with(".spec.ts"))
            .count();
        assert!(specs >= 13, "{specs} spec files");
    }
}
