Write the manual QA plan for GitHub issue #{n} in {repo}: the tests a person runs by hand before the PR opens. You are read-only: no edit, no branch, no comment, no server start or stop. The change is built in the worktree {worktree} at {sha}, and a dev server serves it at {url} (`n/a`: no dev server).

The issue, as the engine read it from GitHub, then the Worker's report on its change when it wrote one (its PR text: what it changed, how it tested it, and what it found that cannot work):
{facts}

The change: `{diffstat}`. Files: {files}.

Read only the files you need in {worktree} to find the routes, screens, roles and data a person reaches the change by.

Rules:

- A tester who did not write the code runs each test as written. Plan no test that the Worker's report names as not possible (a screen, a menu item or a route that does not exist, data with no way to make it, a command that cannot run here), and no test that you find no way to run in the code.
- Each test: one thing a person sees or does, on a route of {url}, or in the worktree {worktree} when that URL is `n/a`, as one role. Its exact steps a person follows without the code; the expected result in one sentence they can check by eye.
- Each test names its data in `data`: the records, accounts or files it needs and how to make each of them (a seed command, a fixture, the steps in the app), or `none`. Plan no test whose data has no way to make it, and no test that changes data other people share (a shared tenant, account or environment).
- A command-line test names the full command and the folder to run it in (such as {worktree}). Never a command that starts a second dev server for the project or stops the one at {url}.
- No test is possible (the change has nothing a person can see, run or check): answer `{"none": "<one sentence why>"}` and nothing else. When the URL is `n/a` there is no server: plan the tests a person runs without one, in the worktree {worktree} (read the diff, run a command, open a file), each with its steps and expected result.
- Round {round}. Earlier results: {prior}. Keep each earlier PASS whose route and role the fix did not touch, with its `result`; test each earlier FAIL again, and each test on the same route or role. An earlier NOT TESTABLE is no PASS: plan it again only when its reason no longer holds, never with a `result`.

Answer with one JSON object: `{"question": …, "evidence": …, "login": <string or null>, "tests": [...]}`, or `{"none": "<one sentence why>"}`. Its fields:

{
"question": "<Test <what the change does, in 3 to 6 words>: <N> tests>",
"evidence": "<one sentence: the issue's criteria the plan covers, or why it should be split>",
"login": "<role and account, or null>",
"tests": [
{ "id": "QA1", "criterion": "<A1, Edge, Layout>", "role": "<role>", "title": "<one line, what passes>", "data": "<what it needs and how to make it, or none>", "steps": ["<step>", "<step>"], "expected": "<one sentence>", "result": null }
]
}

A kept earlier PASS has `"result": "pass"`; every other test `"result": null`.

{editable}
