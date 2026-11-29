# Jarvis HUD: brief for the design proposals

Goal: a browser page (a claude.ai Artifact) that shows the state of a `/jarvis` run and lets the owner answer its questions and send it commands. Theme: a cinematic Iron Man style HUD (the aesthetic only: no Marvel logos, names of characters other than "Jarvis", or trademarks). The owner is one person, a frontend engineer; the page is private.

## What the page shows (data model, written by the Jarvis session through ArtifactData on each wake)

- `run` (one doc): state `booting | working | waiting | stopped`, iteration name, startedAt, lastWake, nextWake, counts {todo, working, inReview, merged, blocked}.
- `items/{repo-n}`: n, repo, title, issueUrl, class (Done, Skipped, BLOCKED, Chained, Umbrella, In review, Resume, Todo), tier (`sonnet/medium`, `sonnet/high`, `opus/medium`), track (standard, brainstorm, hand-off), tldr (3 to 5 sentences: what the issue asks, why, the acceptance criteria), links [{label, url}] (issue, parent, Figma, PR, related PRs), worker {name `gh-<n>`, state working|blocked|done|failed, port}, pr {url, number, review (APPROVED, CHANGES_REQUESTED, REVIEW_REQUIRED), checks (pass, pending, fail), mergeable, gates [bool, bool, bool, bool]}, chased (bool), next (one line), updatedAt.
- `questions/{id}`: item, question, recommended, evidence, options [3 strings], status open|answered, answer (free text or an option), askedAt, answeredAt, source (page|terminal).
- `commands/{id}`: type stop|retry|chase|skip, item, status pending|done, createdAt.
- `log/{id}`: wake time, one line per change (for a timeline or a console strip).

## What the owner does on the page

- Answer a question: pick one of 3 options or type a free answer; the recommended option is marked and the evidence is readable. The issue TLDR and links are visible beside the question so the answer is contextual.
- Commands: Stop (ends the run after the current wake), and per item: Retry worker, Chase now, Skip item.
- Watch: items, workers, PRs with their 4 merge gates, blocked rows, next wake countdown.

## Mechanism facts (label each in the artifact as verified or unverified with what it would take)

- The page runs as a claude.ai Artifact. `db` capability (shared documents, live `onSnapshot`), `user` capability (owner check). Reference: runtime contract 0.2.92. A page cannot wake the Jarvis session: an answer reaches it on the next wake (2 minutes while a question is open, otherwise 10 or 30 minutes). Show that delay honestly.
- Audio needs a user gesture before it can play (browser autoplay policy): a "Boot" or "Engage" control must precede any sound. Spoken alerts: `speechSynthesis` (Web Speech API) in Chrome and Safari; absent on some browsers, so the page needs a silent fallback.
- `prefers-reduced-motion`: every animation needs a reduced variant; state must be readable without motion.
- Fonts only from Google Fonts; scripts only from cdnjs, jsdelivr, unpkg. Dark and light: the HUD is dark by nature; say how a light OS theme is handled (stay dark is acceptable for a HUD, say so).
- Phone width (390px) and desktop (1440px): the page must work on both; the owner answers from a phone at times.
- Contrast: compute the ratio of body text and of the accent on the dark field; state the numbers.

## Deliverable

One Design artifact (canvas) with 5 distinct proposals as artboards, each at desktop width and with a phone variant, plus a short text card per proposal: name, the idea in two sentences, what it does better than the others, its risk, and the verified/unverified table of the mechanisms it leans on. "Distinct" means different layouts and different interaction models, not five recolors. Candidates to consider: a cockpit with a central core and radial panels; a mission-control grid of tiles; a conversation-first console where the questions are the main object and the status is a strip; a timeline/scan layout that reads the run as a sequence; a single focused "current decision" screen with everything else behind a rail. Every proposal shows the question card with a TLDR, the gates, a blocked row, the countdown, and the Stop control in at least one state.

Honest rules: no gradient text; motion carries meaning (state change, new question) and is not decoration everywhere; type is readable at 14px minimum on the phone; no emoji as markers.
