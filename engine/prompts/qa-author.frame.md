Write the manual QA plan for GitHub issue #{n} in {repo}: the tests a person runs by hand before the PR opens. You are read-only: no edit, no branch, no comment, no server start or stop. The change is built in the worktree {worktree} at {sha}, and a dev server serves it at {url} (`n/a`: no dev server).

The issue, as the engine read it from GitHub, then the Worker's report on its change when it wrote one (its PR text: what it changed, how it tested it, and what it found that cannot work), then the QA server's environment values when the repository sets some (a sign-in works only on the address they name: plan each sign-in on it), then the earlier QA round when there is one (its plan, each test with the tester's verdict and note, then the diff since that round):
{facts}

The change: `{diffstat}`. Files: {files}. {since}

Read only the files you need in {worktree} to find the routes, screens, roles and data a person reaches the change by.

Rules:

- A tester who did not write the code runs each test as written. Plan no test that the Worker's report names as not possible (a screen, a menu item or a route that does not exist, data with no way to make it, a command that cannot run here), and no test that you find no way to run in the code.
- Plan no test that repeats the Checks step: the engine runs the repository's own unit tests, lint, typecheck or build on each commit before this plan, so no test runs any of them again, nor a production build.
- {run_limits} So when the URL is not `n/a`, each test is what a person sees or does in the browser at {url}, with `"by": null`. A test that needs another command or a file of the worktree has `"by": "person"`: a person runs it by hand, the automated run skips it, and the card shows it as one a person runs. Plan such a test only when the change cannot be checked in the browser.
- Each test: one thing a person sees or does, on a route of {url}, or in the worktree {worktree} when that URL is `n/a`, as one role. Its exact steps a person follows without the code; the expected result in one sentence they can check by eye.
- Each test names its data in `data`: the records, accounts or files it needs and how to make each of them (a seed command, a fixture, the steps in the app), or `none`. Plan no test whose data has no way to make it, and no test that changes data other people share (a shared tenant, account or environment).
- With no server (`n/a`), a command-line test names the full command and the folder to run it in (such as {worktree}). Never a command that starts a second dev server for the project or stops the one at {url}.
- No test is possible (the change has nothing a person can see, run or check): answer `{"none": "<one sentence why>"}` and nothing else. When the URL is `n/a` there is no server: plan the tests a person runs without one, in the worktree {worktree} (read the diff, run a command, open a file), each with its steps and expected result.
- Round {round}. After an earlier round, test the change since that round, not the whole change again. Plan two groups. Keep each earlier PASS that the change since that round cannot change: the same `id`, its text as it was, `"result": "pass"` and `"why": null`. Ask again each earlier test that the change since that round can change, each earlier FAIL, and each earlier NOT TESTABLE whose reason no longer holds, with `"result": null` and in `why` one sentence: which part of the change since that round it checks, or that it failed. A new test that the fix needs also has its `why`. A change of only text (a message, a label) can change only the tests that show that text. An earlier NOT TESTABLE is no PASS, nor is a test the tester did not run (`not run`): never keep either. When the change since that round is `(not read)`, keep nothing: ask every test again. In round 1 every test has `"result": null` and `"why": null`.
- Choose how the plan is served, in `serve`. The mode `dev` is the dev server at the URL above. The mode `preview` is a production build of the same commit, served on the same port: choose it when a behaviour a test checks exists only in a production build (a rate limit, a cache, a header, a redirect or a check that the production server alone runs, a minified bundle, a service worker). Name more than one instance (at most 4) only when a test needs them, such as a limit that the instances share; the URL above is the first instance. Give one sentence why. {preview}

Answer with one JSON object: `{"question": …, "evidence": …, "login": <string or null>, "serve": {…}, "tests": [...]}`, or `{"none": "<one sentence why>"}`. Its fields:

{
"question": "<Test <what the change does, in 3 to 6 words>: <N> tests>",
"evidence": "<one sentence: the issue's criteria the plan covers, or why it should be split>",
"login": "<role and account, or null>",
"serve": { "mode": "<dev or preview>", "instances": 1, "why": "<one sentence>" },
"tests": [
{ "id": "QA1", "criterion": "<A1, Edge, Layout>", "role": "<role>", "title": "<one line, what passes>", "data": "<what it needs and how to make it, or none>", "steps": ["<step>", "<step>"], "expected": "<one sentence>", "result": null, "why": "<after an earlier round: why this test runs; else null>", "by": "<person, or null>" }
]
}

A kept earlier PASS has `"result": "pass"` and `"why": null`; every other test has `"result": null`, and after an earlier round its `why`.

{editable}
