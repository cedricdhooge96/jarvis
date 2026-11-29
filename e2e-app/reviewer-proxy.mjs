// The reviewer proxy of the merge try (Plan 3C Task 3, Ruling 3C-P1): the test repository's one
// account cannot approve its own PR, so this small proxy stands at `--github-url`, forwards
// everything to its upstream and forges two things only:
// - the reviewer: on a `PrFacts` answer of a PR with an approval, one `reviewer-a` review of the
//   head the harness named, and the answer to that person's `RequestReviews`;
// - GitHub's computed `reviewDecision` on that answer (no required reviews read `null` on the test
//   repository, which would take the `Ask(NoReview)` branch).
//
//   node e2e-app/reviewer-proxy.mjs --upstream <url> [--port <n>]
//
// It prints `listening <url>`, on 127.0.0.1 only. Its own routes: `POST /_proxy/approve {repo, pr, head}`
// and `GET /_proxy/recorded` (`{requestReviews: [variables, …], merges: [variables, …], replies:
// [variables, …], facts: n}`: the reviewer's asks it answered, and each `MergePullRequest` and
// `AddPullRequestReviewThreadReply` it forwarded, so the real try too proves what the app asked to
// merge and that the app, not the agent, posted the replies: only the app's calls pass here). Each header goes on unchanged, the token too, and is never logged,
// but `accept-encoding`: the two answers it rewrites must come as plain JSON. One that does not is a
// loud 502, as a silent pass would forge nothing and stall the try far from the cause.
import { createServer, request as httpRequest } from "node:http";
import { request as httpsRequest } from "node:https";
import { fileURLToPath } from "node:url";
import { parseArgs } from "node:util";

/** The forged reviewer, as `reviewer_ids_of` needs it to re-request them. */
const REVIEWER = { login: "reviewer-a", __typename: "User", id: "U_reviewer_a" };

/** Headers of one connection, never forwarded (RFC 9110, 7.6.1), and `host`, the upstream's own. */
const HOP_BY_HOP = new Set(["connection", "host", "keep-alive", "proxy-authenticate", "proxy-authorization", "proxy-connection", "te", "trailer", "transfer-encoding", "upgrade"]);

/** `headers` without those of one connection. */
function endToEnd(headers) {
  return Object.fromEntries(Object.entries(headers).filter(([name]) => !HOP_BY_HOP.has(name)));
}

/** The whole body of a request or response stream. */
async function bytesOf(stream) {
  const chunks = [];
  for await (const chunk of stream) {
    chunks.push(chunk);
  }
  return Buffer.concat(chunks);
}

/** `bytes` as JSON, or null when they are none. */
function jsonOf(bytes) {
  try {
    return JSON.parse(bytes.toString());
  } catch {
    return null;
  }
}

/** Now, as GitHub writes a time: no fraction. */
function nowStamp() {
  return new Date().toISOString().replace(/\.\d+Z$/, "Z");
}

/** Sets `node.updatedAt` to the approval's time when that is newer: the probe then sees it. */
function touch(node, approval) {
  if (!(Date.parse(node.updatedAt) >= Date.parse(approval.at))) {
    node.updatedAt = approval.at;
  }
}

/**
 * `node`, a `PrFacts` node, with the approval: one `reviewer-a` review of the approved head in the
 * one review list `pr_facts.graphql` reads, `latestReviews`, which holds a login once (an older
 * entry of theirs would hold G3 for good); the decision GitHub would compute.
 */
function forgeFacts(node, approval) {
  const others = (node.latestReviews?.nodes ?? []).filter((review) => review.author?.login !== REVIEWER.login);
  const review = { state: "APPROVED", submittedAt: approval.at, commit: { oid: approval.head }, author: REVIEWER };
  node.latestReviews = { ...node.latestReviews, nodes: [...others, review] };
  node.reviewDecision = approval.head === node.headRefOid ? "APPROVED" : "REVIEW_REQUIRED";
  touch(node, approval);
}

/** The key of the approval of PR `number` of `repo`: a number alone would forge another repository's PR. */
function approvalKey(repo, number) {
  return `${repo}#${number}`;
}

/** What the `operation` answer `body` becomes under `approvals` ({@link approvalKey} to `{head, at}`); true when it changed. */
function forge(operation, variables, body, approvals) {
  const repository = body?.data?.repository;
  if (!repository) {
    return false;
  }
  const repo = `${variables?.owner}/${variables?.name}`;
  if (operation === "PrFacts") {
    const approval = approvals.get(approvalKey(repo, variables?.number));
    if (!approval || !repository.pullRequest) {
      return false;
    }
    forgeFacts(repository.pullRequest, approval);
    return true;
  }
  // `ProbePulls`: `p<n>: pullRequest(number: $p<n>)`, the number in the alias's variable.
  let changed = false;
  for (const [alias, number] of Object.entries(variables ?? {})) {
    const approval = approvals.get(approvalKey(repo, number));
    if (/^p\d+$/.test(alias) && approval && repository[alias]) {
      touch(repository[alias], approval);
      changed = true;
    }
  }
  return changed;
}

/** Whether `variables` of a `RequestReviews` name the forged reviewer and no one else. */
function asksOnlyTheReviewer({ userIds, botIds } = {}) {
  return Array.isArray(userIds) && userIds.length === 1 && userIds[0] === REVIEWER.id && (botIds ?? []).length === 0;
}

function answerJson(response, status, value) {
  const body = JSON.stringify(value);
  response.writeHead(status, { "content-type": "application/json", "content-length": Buffer.byteLength(body) });
  response.end(body);
}

/** One request to `upstream`: resolves with its response, whose body is still to read. */
function forward(upstream, request, body) {
  const url = new URL(upstream);
  const send = url.protocol === "https:" ? httpsRequest : httpRequest;
  const { "accept-encoding": _encodings, ...kept } = endToEnd(request.headers);
  const headers = { ...kept, host: url.host };
  if (body.length > 0) {
    headers["content-length"] = body.length;
  }
  const path = `${url.pathname.replace(/\/$/, "")}${request.url}`;
  return new Promise((done, fail) => {
    const out = send(url.origin + path, { method: request.method, headers }, done);
    out.once("error", fail);
    out.end(body);
  });
}

/**
 * Starts the proxy on 127.0.0.1 and resolves with `{url, server}`. `port` 0 takes a free one.
 */
export function startProxy({ upstream, port = 0 }) {
  /** {@link approvalKey} to `{head, at}`: the last approval the harness named. */
  const approvals = new Map();
  const requestReviews = [];
  const merges = [];
  const replies = [];
  /** How many `PrFacts` reads (the engine's read of a PR) the proxy forwarded: a rise is a poll that read a PR. */
  let facts = 0;

  const handle = async (request, response) => {
    const body = await bytesOf(request);
    const route = request.url.split("?")[0];
    if (route === "/_proxy/approve" && request.method === "POST") {
      const { repo, pr, head } = jsonOf(body) ?? {};
      if (typeof repo !== "string" || !/^[^/\s]+\/[^/\s]+$/.test(repo) || !Number.isInteger(pr) || typeof head !== "string" || head === "") {
        answerJson(response, 400, { error: "an approval is {repo, pr, head}: owner/name, a PR number and a full commit id" });
        return;
      }
      approvals.set(approvalKey(repo, pr), { head, at: nowStamp() });
      response.writeHead(204);
      response.end();
      return;
    }
    if (route === "/_proxy/recorded" && request.method === "GET") {
      answerJson(response, 200, { requestReviews, merges, replies, facts });
      return;
    }
    const sent = route.endsWith("/graphql") && request.method === "POST" ? jsonOf(body) : null;
    const operation = sent?.operationName;
    if (operation === "RequestReviews" && asksOnlyTheReviewer(sent.variables)) {
      requestReviews.push(sent.variables);
      answerJson(response, 200, { data: { requestReviews: { pullRequest: { id: sent.variables.pullRequestId } } } });
      return;
    }
    if (operation === "MergePullRequest") {
      merges.push(sent.variables);
    }
    if (operation === "PrFacts") {
      facts += 1;
    }
    if (operation === "AddPullRequestReviewThreadReply") {
      replies.push(sent.variables);
    }
    const answer = await forward(upstream, request, body);
    const headers = endToEnd(answer.headers);
    if (operation !== "PrFacts" && operation !== "ProbePulls") {
      response.writeHead(answer.statusCode, headers);
      answer.pipe(response);
      return;
    }
    const bytes = await bytesOf(answer);
    const parsed = answer.headers["content-encoding"] ? null : jsonOf(bytes);
    if (parsed === null) {
      const why = `the reviewer proxy could not read the ${operation} answer (${answer.statusCode}, encoding ${answer.headers["content-encoding"] ?? "none"})`;
      console.error(why);
      answerJson(response, 502, { message: why });
      return;
    }
    const out = forge(operation, sent.variables, parsed, approvals) ? Buffer.from(JSON.stringify(parsed)) : bytes;
    response.writeHead(answer.statusCode, { ...headers, "content-length": out.length });
    response.end(out);
  };

  const server = createServer((request, response) => {
    handle(request, response).catch((error) => {
      // The error's code alone: never a request's headers.
      console.error(`reviewer proxy: ${request.method} ${request.url.split("?")[0]} failed: ${error.code ?? error.name}`);
      if (response.headersSent) {
        response.destroy();
      } else {
        answerJson(response, 502, { message: "the reviewer proxy could not reach its upstream" });
      }
    });
  });
  return new Promise((done, fail) => {
    server.once("error", fail);
    server.listen(port, "127.0.0.1", () => done({ url: `http://127.0.0.1:${server.address().port}`, server }));
  });
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const { values } = parseArgs({ options: { upstream: { type: "string" }, port: { type: "string" } } });
  if (!values.upstream) {
    console.error("usage: reviewer-proxy.mjs --upstream <url> [--port <n>]");
    process.exit(2);
  }
  const { url } = await startProxy({ upstream: values.upstream, port: Number(values.port ?? 0) });
  console.log(`listening ${url}`);
}
