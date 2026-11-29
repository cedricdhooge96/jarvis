Write the manual QA plan for GitHub issue #{n} in {repo}: the tests a person runs by hand before the PR opens. You are read-only: no edit, no branch, no comment, no server start or stop. The change is built in the worktree {worktree} at {sha}, and a dev server serves it at {url} (`n/a`: no dev server).

The issue, as the engine read it from GitHub:
{facts}

The change: `{diffstat}`. Files: {files}.

Read only the files you need in {worktree} to find the routes, screens and roles a person reaches the change by.

Rules:

- Each test: one thing a person sees or does, on a route of {url}, or in the worktree {worktree} when that URL is `n/a`, as one role. Steps a person follows without the code; the expected result in one sentence they can check by eye.
- No test is possible (the change has nothing a person can see, run or check): answer `{"none": "<one sentence why>"}` and nothing else. When the URL is `n/a` there is no server: plan the tests a person runs without one, in the worktree {worktree} (read the diff, run a command, open a file), each with its steps and expected result.
- Round {round}. Earlier results: {prior}. Keep each earlier PASS whose route and role the fix did not touch, with its `result`; test each earlier FAIL again, and each test on the same route or role.

Answer with one JSON object: `{"question": …, "evidence": …, "login": <string or null>, "tests": [...]}`, or `{"none": "<one sentence why>"}`. Its fields:

{
"question": "<Test <what the change does, in 3 to 6 words>: <N> tests>",
"evidence": "<one sentence: the issue's criteria the plan covers, or why it should be split>",
"login": "<role and account, or null>",
"tests": [
{ "id": "QA1", "criterion": "<A1, Edge, Layout>", "role": "<role>", "title": "<one line, what passes>", "steps": ["<step>", "<step>"], "expected": "<one sentence>", "result": null }
]
}

A kept earlier PASS has `"result": "pass"`; every other test `"result": null`.

{editable}
