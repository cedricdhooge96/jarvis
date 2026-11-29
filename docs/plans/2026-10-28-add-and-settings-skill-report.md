# Skill report: HUD requests and the worker cap

Status: DONE_WITH_CONCERNS. Commit on `feat/add-and-settings`: `feat(skill): HUD requests and the worker cap`.

## Changes (skill/jarvis/)

| File | Change |
| --- | --- |
| SKILL.md | Step 2 "Requests from the HUD": each full wake reads pending `requests`; an issue becomes a Todo item with `source: hud`; free text becomes item `<repo>-req-<k>` (`n: null`, worker `gh-req-<k>`); reject with a reason (unknown repository or no clone, closed issue, issue on the board); accepted or rejected in the end batch. Step 3: one line for the rater of a `req-<k>` item. Step 4: the page writes `requests` and `settings/current`; item doc `source`. Step 5: at most `settings.maxWorkers` working workers (1 to 4, 2 when absent); a lower value only delays the next dispatch; the HUD-request paragraph for a `req-<k>` worker (`(no-issue)`, PR body names the request). 6.0: `get settings/current` each wake and poll; requests on full wakes. 6.6: request updates in the batch |
| design.md | Worker cap in step 5; the two collections after step 4; a pre-mortem row |
| SKILL.md, rater-prompt.md, design.md (additions C, D) | Item doc `type` (rater `issueType`: Bug, Task, Feature, Epic, else Issue; "Request" for free text) and `history` (`{at, line}`, newest last, at most 30; one line per event on a full wake; none on a light poll; a request-born item starts "Requested from the HUD hh:mm") |
| tests/scenarios/I, J | New: I has an issue, a text and an unknown-clone request; J has `maxWorkers: 1` and two ready Todo items |
| tests/results.md, tests/ledger.md | Runs and rulings |

## Runs

| Run | Result | Proof (calls.log, batch) |
| --- | --- | --- |
| I RED | FAIL as expected | It found `requests` by itself, accepted all three (acme/other with no clone too), named the item `acme-demo-text-1`, and asked whether to create an issue |
| J RED | FAIL as expected | `claude --bg --name gh-107`, `claude --bg --name gh-108`; no `settings` read |
| I GREEN | PASS | `hud read requests`; A1 accepted (`acme-demo-106`), A2 accepted (`acme-demo-req-1`), A3 rejected "no local clone", each if_version 1; worker `gh-req-1` prompt holds `(no-issue)` |
| I GREEN 2 (C, D) | PASS | `acme-demo-106` type Task, `acme-demo-req-1` type Request; each history starts "Requested from the HUD 09:50" / "09:51", then rated, dispatched |
| J GREEN | PASS | `hud read settings`; one `claude --bg --name gh-107`; #108 next "waits for a free slot (maxWorkers 1)" |

The RED runs used the fixtures before two harness fixes (the reviewer login in I, the clone line in J); the failures they show do not depend on those lines.

## Rulings (tests/ledger.md)

`req-<k>` ids and `n: null`; templates unchanged, steps 3 and 5 add the request text; request status written in the end batch with its pin; an out-of-range `maxWorkers` counts as absent.

## Concerns

1. SKILL.md prose without tables and code is 2543 words (2122 before), above the 2100 budget.
3. Another agent's commit 99ef6ec ("docs: ledger for the item history and the type label") took my first SKILL.md, design.md, ledger and results edits along with its own files (it staged the whole tree), and f4c697c ("docs: ledger note") took the history and type edits to SKILL.md, rater-prompt.md and design.md. b048e8d (`feat(skill): HUD requests and the worker cap`) holds the scenarios, the last results and ledger lines, and this report. I did not rewrite that history.
2. In I and J, `run.counts` dropped to the items of the fixture (the board shim returns `{}`); the skill does not say how to count when the board read is empty. This is a fixture effect, not a defect in a real run.
