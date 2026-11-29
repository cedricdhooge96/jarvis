// The reviewer proxy (Plan 3C Task 3, Ruling 3C-P1) against a local upstream on `node:http`, the
// proxy started as `wdio.conf.mjs` starts it: no app, no GitHub.
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { createServer } from "node:http";
import { createInterface } from "node:readline";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

const PROXY = fileURLToPath(new URL("./reviewer-proxy.mjs", import.meta.url));
const TOKEN = "gho_acme_secret_token";
const H0 = "a0".repeat(20);
const H1 = "b1".repeat(20);
const OLD_UPDATE = "2026-01-02T03:04:05Z";

/** A `PrFacts` node with `head`, and `reviews` in its `latestReviews`. */
function prNode(head, reviews = []) {
  return { id: "PR_31", number: 31, headRefOid: head, reviewDecision: null, updatedAt: OLD_UPDATE, latestReviews: { nodes: reviews } };
}

/** A local upstream: it records each request, and answers with `answer(request)` (`{status, headers, body}`). */
async function startUpstream(t, answer) {
  const seen = [];
  const server = createServer((request, response) => {
    const chunks = [];
    request.on("data", (chunk) => chunks.push(chunk));
    request.on("end", () => {
      const body = Buffer.concat(chunks).toString();
      const entry = { method: request.method, url: request.url, headers: request.headers, body };
      seen.push(entry);
      const { status = 200, headers = {}, body: out = "" } = answer(entry);
      response.writeHead(status, headers);
      response.end(out);
    });
  });
  await new Promise((done) => server.listen(0, "127.0.0.1", done));
  t.after(() => server.close());
  return { seen, url: `http://127.0.0.1:${server.address().port}` };
}

/** The proxy on `upstream`; its stdout's and stderr's text so far in `logs()`. */
async function startProxy(t, upstream) {
  const child = spawn(process.execPath, [PROXY, "--upstream", upstream], { stdio: [null, "pipe", "pipe"] });
  t.after(() => child.kill());
  let printed = "";
  child.stdout.on("data", (chunk) => {
    printed += chunk;
  });
  child.stderr.on("data", (chunk) => {
    printed += chunk;
  });
  const line = await new Promise((done, fail) => {
    child.once("exit", (code) => fail(new Error(`the proxy exited (${code}) before it listened: ${printed}`)));
    createInterface({ input: child.stdout }).once("line", done);
  });
  child.removeAllListeners("exit");
  const url = /^listening (\S+)$/.exec(line)?.[1];
  assert.ok(url, `the proxy said ${JSON.stringify(line)}`);
  return { url, logs: () => printed };
}

function graphql(proxy, operationName, variables) {
  return fetch(`${proxy.url}/graphql`, {
    method: "POST",
    headers: { authorization: `Bearer ${TOKEN}`, "content-type": "application/json" },
    body: JSON.stringify({ query: "query", operationName, variables }),
  });
}

async function approve(proxy, pr, head, repo = "acme/demo") {
  const response = await fetch(`${proxy.url}/_proxy/approve`, { method: "POST", body: JSON.stringify({ repo, pr, head }) });
  assert.equal(response.status, 204, await response.text());
}

/** The proxy on an upstream that answers `PrFacts` with `node`. */
async function factsOf(t, node) {
  const upstream = await startUpstream(t, () => ({ headers: { "content-type": "application/json" }, body: JSON.stringify({ data: { repository: { pullRequest: node }, rateLimit: { cost: 1 } } }) }));
  return { upstream, proxy: await startProxy(t, upstream.url) };
}

async function readFacts(proxy) {
  const answer = await (await graphql(proxy, "PrFacts", { owner: "acme", name: "demo", number: 31 })).json();
  return answer.data.repository.pullRequest;
}

test("it forwards a read unchanged with its headers", async (t) => {
  const body = JSON.stringify({ data: { ok: "ünï" }, extra: [1, 2, 3] });
  const upstream = await startUpstream(t, () => ({
    status: 203,
    headers: { "content-type": "application/json", "x-ratelimit-remaining": "4999", etag: 'W/"abc"', "content-length": String(Buffer.byteLength(body)) },
    body,
  }));
  const proxy = await startProxy(t, upstream.url);

  const rest = await fetch(`${proxy.url}/repos/acme/demo/issues?labels=a%20b&state=open`, { headers: { authorization: `Bearer ${TOKEN}`, "if-none-match": 'W/"old"', "x-other": "kept" } });
  const sent = { query: "q", operationName: "ReadIssues", variables: { owner: "acme", name: "demo", i1: 1 } };
  const posted = await fetch(`${proxy.url}/graphql`, { method: "POST", headers: { authorization: `Bearer ${TOKEN}`, "content-type": "application/json" }, body: JSON.stringify(sent) });

  assert.equal(rest.status, 203);
  assert.equal(await rest.text(), body);
  assert.equal(rest.headers.get("x-ratelimit-remaining"), "4999");
  assert.equal(rest.headers.get("etag"), 'W/"abc"');
  assert.equal(await posted.text(), body);
  const [read, write] = upstream.seen;
  assert.equal(read.method, "GET");
  assert.equal(read.url, "/repos/acme/demo/issues?labels=a%20b&state=open");
  assert.equal(read.headers.authorization, `Bearer ${TOKEN}`, "the token header goes on unchanged");
  assert.equal(read.headers["if-none-match"], 'W/"old"');
  assert.equal(read.headers["x-other"], "kept");
  assert.equal(read.headers["accept-encoding"], undefined, "fetch asks for gzip; the proxy reads plain text");
  assert.equal(read.headers.host, new URL(upstream.url).host, "the upstream's own Host");
  assert.equal(write.method, "POST");
  assert.equal(write.url, "/graphql");
  assert.equal(write.headers.authorization, `Bearer ${TOKEN}`);
  assert.deepEqual(JSON.parse(write.body), sent);
});

test("it listens on 127.0.0.1 and logs no token", async (t) => {
  const { proxy } = await factsOf(t, prNode(H0));

  await approve(proxy, 31, H0);
  await readFacts(proxy);

  assert.equal(new URL(proxy.url).hostname, "127.0.0.1");
  assert.ok(!proxy.logs().includes(TOKEN), proxy.logs());
});

test("an unanswering upstream is a 502 that names no token", async (t) => {
  // A port just closed refuses at once; a port no one ever bound can hang for minutes in WSL.
  const closed = createServer();
  await new Promise((done) => closed.listen(0, "127.0.0.1", done));
  const { port } = closed.address();
  await new Promise((done) => closed.close(done));
  const proxy = await startProxy(t, `http://127.0.0.1:${port}`);

  const answer = await graphql(proxy, "PrFacts", { owner: "acme", name: "demo", number: 31 });

  assert.equal(answer.status, 502);
  assert.ok(!(await answer.text()).includes(TOKEN));
  assert.ok(!proxy.logs().includes(TOKEN), proxy.logs());
});

test("a PR with no approval passes unchanged", async (t) => {
  const node = prNode(H0);
  const { proxy } = await factsOf(t, node);

  await approve(proxy, 99, H0);

  assert.deepEqual(await readFacts(proxy), node);
});

test("the same number in another repository passes unchanged", async (t) => {
  const node = prNode(H0);
  const { proxy } = await factsOf(t, node);

  await approve(proxy, 31, H0, "acme/other");
  await approve(proxy, 31, H0, "globex/demo");

  assert.deepEqual(await readFacts(proxy), node);
});

test("an approval on the head reads APPROVED", async (t) => {
  const copilot = { state: "COMMENTED", author: { login: "copilot-pull-request-reviewer", __typename: "Bot", id: "BOT_c" }, commit: { oid: H0 } };
  const { proxy } = await factsOf(t, prNode(H0, [copilot]));

  await approve(proxy, 31, H0);
  const node = await readFacts(proxy);

  assert.equal(node.reviewDecision, "APPROVED");
  assert.equal(node.latestReviews.nodes.length, 2);
  assert.deepEqual(node.latestReviews.nodes[0], copilot);
  const review = node.latestReviews.nodes[1];
  assert.deepEqual(review.author, { login: "reviewer-a", __typename: "User", id: "U_reviewer_a" });
  assert.equal(review.state, "APPROVED");
  assert.deepEqual(review.commit, { oid: H0 });
  assert.match(review.submittedAt, /^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}Z$/, "as GitHub writes a time");
  assert.ok(Date.parse(node.updatedAt) >= Date.parse(review.submittedAt), "updatedAt no older than the approval");
});

test("an approval of an older head reads REVIEW_REQUIRED and approved earlier", async (t) => {
  const { proxy } = await factsOf(t, prNode(H1));

  await approve(proxy, 31, H0);
  const node = await readFacts(proxy);

  assert.equal(node.reviewDecision, "REVIEW_REQUIRED");
  assert.equal(node.latestReviews.nodes.length, 1);
  assert.deepEqual(node.latestReviews.nodes[0].commit, { oid: H0 }, "the review stays on the head it approved, so `approved_earlier` reads it");
  assert.equal(node.latestReviews.nodes[0].state, "APPROVED");
});

test("a second approval replaces the first: one reviewer-a review, whatever the upstream holds", async (t) => {
  const dismissed = { state: "DISMISSED", author: { login: "reviewer-a", __typename: "User", id: "U_reviewer_a" }, commit: { oid: H0 } };
  const { proxy } = await factsOf(t, prNode(H1, [dismissed]));

  await approve(proxy, 31, H0);
  await approve(proxy, 31, H1);
  const node = await readFacts(proxy);

  assert.deepEqual(
    node.latestReviews.nodes.map((review) => [review.author.login, review.state, review.commit.oid]),
    [["reviewer-a", "APPROVED", H1]],
  );
  assert.equal(node.reviewDecision, "APPROVED");
});

test("the probe's updatedAt moves on an approval", async (t) => {
  const line = { state: "OPEN", isDraft: false, updatedAt: OLD_UPDATE, headRefOid: H0, mergeable: "MERGEABLE" };
  const newer = { ...line, updatedAt: "2999-01-01T00:00:00Z" };
  const upstream = await startUpstream(t, () => ({ body: JSON.stringify({ data: { repository: { p31: line, p32: line, p33: newer }, rateLimit: { cost: 1 } } }) }));
  const proxy = await startProxy(t, upstream.url);
  const probe = async () => (await (await graphql(proxy, "ProbePulls", { owner: "acme", name: "demo", p31: 31, p32: 32, p33: 33 })).json()).data.repository;

  assert.equal((await probe()).p31.updatedAt, OLD_UPDATE, "no approval yet");
  await approve(proxy, 31, H0);
  await approve(proxy, 33, H0);
  const after = await probe();

  assert.ok(Date.parse(after.p31.updatedAt) > Date.parse(OLD_UPDATE));
  assert.deepEqual(after.p32, line, "another PR passes unchanged");
  assert.equal(after.p33.updatedAt, newer.updatedAt, "never older than GitHub's own");
});

test("the probe of another repository's same number does not move", async (t) => {
  const line = { state: "OPEN", isDraft: false, updatedAt: OLD_UPDATE, headRefOid: H0, mergeable: "MERGEABLE" };
  const upstream = await startUpstream(t, () => ({ body: JSON.stringify({ data: { repository: { p31: line }, rateLimit: { cost: 1 } } }) }));
  const proxy = await startProxy(t, upstream.url);

  await approve(proxy, 31, H0, "acme/other");
  const answer = await (await graphql(proxy, "ProbePulls", { owner: "acme", name: "demo", p31: 31 })).json();

  assert.deepEqual(answer.data.repository.p31, line);
});

test("the reviewer's RequestReviews is answered locally and recorded", async (t) => {
  const upstream = await startUpstream(t, () => ({ status: 500, body: "must not be reached" }));
  const proxy = await startProxy(t, upstream.url);
  const variables = { pullRequestId: "PR_31", userIds: ["U_reviewer_a"], botIds: [], union: true };

  const answer = await graphql(proxy, "RequestReviews", variables);

  assert.equal(answer.status, 200);
  assert.deepEqual(await answer.json(), { data: { requestReviews: { pullRequest: { id: "PR_31" } } } });
  assert.deepEqual(upstream.seen, [], "never forwarded");
  const recorded = await (await fetch(`${proxy.url}/_proxy/recorded`)).json();
  assert.deepEqual(recorded, { requestReviews: [variables], merges: [], replies: [], facts: 0 });
});

test("another RequestReviews is forwarded", async (t) => {
  const answer = JSON.stringify({ data: { requestReviews: { pullRequest: { id: "PR_31" } } } });
  const upstream = await startUpstream(t, () => ({ body: answer }));
  const proxy = await startProxy(t, upstream.url);
  const others = [
    { pullRequestId: "PR_31", userIds: ["U_other"], botIds: [], union: true },
    { pullRequestId: "PR_31", userIds: ["U_reviewer_a", "U_other"], botIds: [], union: true },
    { pullRequestId: "PR_31", userIds: ["U_reviewer_a"], botIds: ["BOT_c"], union: true },
    { pullRequestId: "PR_31", userIds: [], botIds: ["BOT_c"], union: true },
  ];

  for (const variables of others) {
    assert.equal(await (await graphql(proxy, "RequestReviews", variables)).text(), answer);
  }

  assert.deepEqual(
    upstream.seen.map((request) => JSON.parse(request.body).variables),
    others,
  );
  assert.deepEqual(await (await fetch(`${proxy.url}/_proxy/recorded`)).json(), { requestReviews: [], merges: [], replies: [], facts: 0 });
});

test("the merge goes through unchanged and recorded, with its expected head", async (t) => {
  const answer = JSON.stringify({ data: { mergePullRequest: { pullRequest: { id: "PR_31", state: "MERGED" } } } });
  const upstream = await startUpstream(t, () => ({ body: answer }));
  const proxy = await startProxy(t, upstream.url);
  const variables = { pullRequestId: "PR_31", expectedHeadOid: H1, mergeMethod: "SQUASH" };

  assert.equal(await (await graphql(proxy, "MergePullRequest", variables)).text(), answer);

  assert.deepEqual(JSON.parse(upstream.seen[0].body).variables, variables);
  assert.deepEqual(await (await fetch(`${proxy.url}/_proxy/recorded`)).json(), { requestReviews: [], merges: [variables], replies: [], facts: 0 });
});

test("a thread reply goes through unchanged and recorded: only the app's calls pass the proxy (user-flow P1)", async (t) => {
  const answer = JSON.stringify({ data: { addPullRequestReviewThreadReply: { comment: { id: "PRRC_1", url: "https://github.com/acme/demo/pull/31#discussion_r1" } } } });
  const upstream = await startUpstream(t, () => ({ body: answer }));
  const proxy = await startProxy(t, upstream.url);
  const variables = { threadId: "PRRT_31_2", body: "Handled the empty list; a test covers it." };

  assert.equal(await (await graphql(proxy, "AddPullRequestReviewThreadReply", variables)).text(), answer);

  assert.deepEqual(JSON.parse(upstream.seen[0].body).variables, variables);
  assert.deepEqual(await (await fetch(`${proxy.url}/_proxy/recorded`)).json(), { requestReviews: [], merges: [], replies: [variables], facts: 0 });
});

test("each PrFacts read it forwards is counted: a rise is a poll that read a PR (the merge try's wait)", async (t) => {
  const { proxy } = await factsOf(t, prNode(H0));
  const facts = async () => (await (await fetch(`${proxy.url}/_proxy/recorded`)).json()).facts;

  assert.equal(await facts(), 0);
  await readFacts(proxy);
  await readFacts(proxy);

  assert.equal(await facts(), 2);
});

test("an answer it must rewrite and cannot read is a loud 502, never a silent pass", async (t) => {
  const facts = JSON.stringify({ data: { repository: { pullRequest: prNode(H0) } } });
  for (const answer of [{ headers: { "content-encoding": "gzip" }, body: facts }, { body: "<html>not json</html>" }, { body: "" }]) {
    const upstream = await startUpstream(t, () => answer);
    const proxy = await startProxy(t, upstream.url);
    for (const operation of ["PrFacts", "ProbePulls"]) {
      const response = await graphql(proxy, operation, { owner: "acme", name: "demo", number: 31, p31: 31 });
      assert.equal(response.status, 502, JSON.stringify(answer));
      assert.match(await response.text(), /could not read/);
    }
    assert.match(proxy.logs(), /could not read/, "on the proxy's stderr too");
  }
});

test("an answer it need not rewrite passes whatever it holds", async (t) => {
  const upstream = await startUpstream(t, () => ({ status: 500, body: "<html>not json</html>" }));
  const proxy = await startProxy(t, upstream.url);

  const response = await graphql(proxy, "ReadIssues", { owner: "acme", name: "demo", i1: 1 });

  assert.equal(response.status, 500);
  assert.equal(await response.text(), "<html>not json</html>");
});

test("an approval that names no repository, PR or head is refused", async (t) => {
  const { proxy } = await factsOf(t, prNode(H0));

  const repo = "acme/demo";
  for (const body of [{ repo, pr: "31", head: H0 }, { repo, pr: 31 }, { repo, head: H0 }, { pr: 31, head: H0 }, { repo: "demo", pr: 31, head: H0 }, "not json"]) {
    const answer = await fetch(`${proxy.url}/_proxy/approve`, { method: "POST", body: typeof body === "string" ? body : JSON.stringify(body) });
    assert.equal(answer.status, 400, JSON.stringify(body));
  }
});
