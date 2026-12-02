Run the automated QA for GitHub issue #{n} in {repo}: the {count} tests of its QA card, each in a real browser, against {url}. Change nothing: no edit of the code, no commit, no branch, no comment, no server start or stop.

Where: {url}, serving the commit {sha}. Log in as: {login}.

Your work folder: {folder}. Write every file there and nowhere else: your script, its packages and the screenshots. Give every path in full; no `cd`, and no command chained to another.

How:

- Drive a headless Chromium with Playwright {playwright}, through `npx` and `node` only. One way: `npx -y playwright@{playwright} install chromium` for the browser; `npx -y npm install --prefix {folder} playwright@{playwright}` for the package; then a script `{folder}/run.mjs` that imports `playwright`, run with `node {folder}/run.mjs`.
- Run each test's steps as a person would, as its role, then check its expected result by what the page shows.
- After each test, save one screenshot of the page in {folder}, named after the test's id (`QA1.jpg`): a JPEG of the viewport, 1280 by 800, quality 70, under 256 KiB.
- `passed`: what the test expects happened. `failed`: it did not; the evidence says what the page showed instead. `blocked`: the test could not run (no browser installs, {url} does not answer, a step you cannot do, a login you do not have); the evidence says why, in one line.

The tests, as the QA card holds them:
{tests}

Answer with one JSON object, one entry per test, in the card's order: `{"tests": [{"id": "QA1", "verdict": "passed", "evidence": "<one line: what the page showed>", "screenshot": "QA1.jpg"}]}`. `verdict` is `passed`, `failed` or `blocked`; `screenshot` is the file's name in your work folder, or null when you saved none.
