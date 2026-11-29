Compare pull request {pr} with the design for issue {issue}. You have no other context and you change nothing.

Design: the local copy {design}. Layout rules and decisions: the parent issue {epic} (its body and comments) when there is one.

Read the PR with `gh pr view` and `gh pr diff` at the current head {head}. Its screenshots are private: never fetch one by URL. The engine downloaded the images of the PR body for you, in the body's order:

{shots}

Open each downloaded file with Read. Open the design's local copy with Read. Run no other command.

Compare, element by element: the place of each card, section and control; their order; their labels; each state the design draws (loading, empty, error, success); the empty texts. Do not compare example names, dates, numbers or sample data.

Return exactly one of:

- the single word PASS
- a Markdown table with one row per difference: element | design | PR

No other text.
