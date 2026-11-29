// The fresh public repository (D19, P5-R8, P5-R17 to P5-R20, P5-C5; spec §9.8, §10 rule 13): the
// tracked files of one commit, in a new folder, as one new commit. It is a gate, not an editor: it
// leaves files out and stops on a hit, and never changes a line. It never pushes, adds no remote and
// makes no repository on a code host: the user does that by hand after reading what it prints.
//
//   node scripts/fresh-repo.mjs <out> --author-name <name> --author-email <login>@users.noreply.github.com
//                               [--ref <rev>] [--list <file>] [--source <repo>]
//
// - `<out>` is a new or empty folder, outside the source repository.
// - The author (and committer) is the two options, never the source's git config (P5-R20); the
//   e-mail must be a GitHub noreply address.
// - `--ref` is the commit to take (default `main`); `--source` the repository (default the one this
//   script lives in); `--list` the untracked list of real names, `{"names": [...]}` (default
//   `<source>/fresh-repo.local.json`; `fresh-repo.local.example.json` shows it). The list must exist.
// - The tracked `scripts/fresh-repo.allow.json` of the ref holds the made-up values that may go public
//   (`allow`: one exact text each, with its reason) and every binary file (`binaries`: exact path and
//   SHA-256, with its reason), P5-R18 and P5-C5.
//
// The steps, each a stop with exit 1 when it fails (nothing is committed then):
// 1. The ref's blobs, raw (`git cat-file`: no filter, no `export-subst`, no network), without the ruled
//    paths (LEFT_OUT) and without each file that `THIRD_PARTY.md` marks `out`. A symlink or a
//    submodule stops the run. Each `in` row must match files and keep its licence notice; `LICENSE`
//    must be there.
// 2. The ledger folder (LEFT_OUT[0], with its slash) goes into the public `.gitignore`.
// 3. The scan (RULES, the listed names, the private slug) over each text file and each path; each
//    binary must be in the allow file by path and hash, and its bytes are searched for the names. A hit
//    stops the run with its file and line, unless an exact allow entry, a reserved value (RFC 2606,
//    RFC 6761) or a licence notice (P5-C4) passes it. Each pass is printed.
// 4. The doc links: a relative Markdown link must resolve, and no file but history names a left-out
//    path that the public `.gitignore` does not ignore (P5-R19).
// 5. The commit metadata is scanned; `git init`, no file the public `.gitignore` ignores, one commit
//    with no hook, no signing and no global config.
// 6. The public tree's own root `npm test`, run in `<out>`.
// Exit 0: the folder is ready to read; exit 1: stopped; exit 2: a usage error.
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { chmodSync, existsSync, mkdirSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { basename, dirname, isAbsolute, join, normalize, relative, resolve, sep } from "node:path";
import { fileURLToPath } from "node:url";

/** The tracked folders that never go public (D19): the plan ledgers and the private runners. */
export const LEFT_OUT = [".superpowers", "ci/runners"];

/** History keeps its words: the plans and the design specs may name a left-out path. */
const HISTORY = ["docs/plans/", "docs/design/"];

/** The tracked list of made-up values and binaries, read from the ref's own tree. */
export const ALLOW_FILE = "scripts/fresh-repo.allow.json";

const NOREPLY_DOMAIN = "users.noreply.github.com";

/**
 * The scan's rules: an id and a pattern (global). Each pattern is written so that its own source text
 * does not match it, so this file passes its own scan.
 */
const RULES = [
  {
    id: "secret",
    pattern: /gh[opusr]_[A-Za-z0-9]{20,}|github_pat_[A-Za-z0-9_]{20,}|sk-ant-[A-Za-z0-9_-]{8,}|-----BEGIN (?:[A-Z]+ )*PRIVATE KEY-----|AKIA[0-9A-Z]{16}|xox[abprs]-[A-Za-z0-9-]{10,}/g,
  },
  // A home folder with a name in it (any letter), with or without a slash after it; `/home/<name>/` is a placeholder.
  { id: "home-path", pattern: /\/(?:home|Users)\/[\p{L}\p{N}_](?:[\p{L}\p{N}_.-]*[\p{L}\p{N}_-])?|[A-Za-z]:\\+Users\\+[\p{L}\p{N}_](?:[\p{L}\p{N}_.-]*[\p{L}\p{N}_-])?/gu },
  // An image's `@2x.png` is a density suffix, not an address.
  { id: "email", pattern: /[A-Za-z0-9._%+-]+@[A-Za-z0-9-]+(?:\.[A-Za-z0-9-]+)*\.(?!(?:png|jpe?g|svg|gif|webp)\b)[A-Za-z]{2,}\b/g },
  { id: "ts-net", pattern: /[A-Za-z0-9-]+(?:\.[A-Za-z0-9-]+)*\.ts\.net\b/gi },
  // RFC 1918, and the shared range 100.64/10 (the range a tailnet gives its machines).
  {
    id: "private-ipv4",
    pattern: /(?<![0-9.])(?:10(?:\.\d{1,3}){3}|172\.(?:1[6-9]|2\d|3[01])(?:\.\d{1,3}){2}|192\.168(?:\.\d{1,3}){2}|100\.(?:6[4-9]|[7-9]\d|1[01]\d|12[0-7])(?:\.\d{1,3}){2})(?![0-9]|\.\d)/g,
  },
  // A link to a private page (a design canvas, a session, a chat), with its whole id: one entry passes one link.
  { id: "claude-link", pattern: /claude\.ai\/(?:code\/)?(?:artifact\/|session_|chat\/|share\/|project\/)[A-Za-z0-9_-]*/gi },
];

/** Rule ids an allow entry may name: RULES and the private slug (a listed name is never allowed). */
const RULE_IDS = [...RULES.map((rule) => rule.id), "private-slug"];

/** Licence notices keep their authors' names and addresses (P5-C4), each in its own file only. */
const NOTICE_RULES = ["name", "email"];
const NOTICE_FILES = ["LICENSE"];
const NOTICE_NAME = /^(?:LICEN[CS]E|COPYING|NOTICE)(?:[.-].*)?$|-LICEN[CS]E\.(?:txt|md)$/i;

/** Domains a standard reserves (RFC 2606, RFC 6761): an address there is nobody's. */
const RESERVED_DOMAINS = ["example.com", "example.org", "example.net"];
const RESERVED_TLDS = ["test", "example", "invalid", "localhost"];

/** The line the public `.gitignore` must hold. */
const LEDGER_IGNORE = `${LEFT_OUT[0]}/`;

/** Git with no global or system config, no prompt and no lazy fetch: nothing but the repository's own objects. No hook and no fsmonitor runs. */
const GIT_ENV = {
  ...process.env,
  GIT_CONFIG_GLOBAL: "/dev/null",
  GIT_CONFIG_NOSYSTEM: "1",
  GIT_TERMINAL_PROMPT: "0",
  GIT_NO_LAZY_FETCH: "1",
  GIT_CONFIG_COUNT: "2",
  GIT_CONFIG_KEY_0: "core.hooksPath",
  GIT_CONFIG_VALUE_0: "/dev/null",
  GIT_CONFIG_KEY_1: "core.fsmonitor",
  GIT_CONFIG_VALUE_1: "false",
};

class Stop extends Error {}
class Usage extends Error {}

/** A glob (`*` in one path part, `**` across parts, `?` one character) as an anchored pattern. */
export function globPattern(glob) {
  let source = "";
  for (let i = 0; i < glob.length; i += 1) {
    const char = glob[i];
    if (char === "*" && glob[i + 1] === "*") {
      source += glob[i + 2] === "/" ? "(?:.*/)?" : ".*";
      i += glob[i + 2] === "/" ? 2 : 1;
    } else if (char === "*") source += "[^/]*";
    else if (char === "?") source += "[^/]";
    else source += char.replace(/[.+^${}()|[\]\\]/g, "\\$&");
  }
  return new RegExp(`^${source}$`);
}

const matches = (globs, path) => globs.some((glob) => globPattern(glob).test(path));

function sh(command, args, options = {}) {
  const result = spawnSync(command, args, { encoding: "utf8", maxBuffer: 1024 * 1024 * 1024, ...options });
  if (result.error) throw result.error;
  return result;
}

function git(cwd, args, options = {}) {
  const result = sh("git", args, { cwd, env: GIT_ENV, ...options });
  if (result.status !== 0) throw new Stop(`git ${args[0]} failed: ${result.stderr.toString().trim()}`);
  return result.stdout;
}

function parseArgs(argv) {
  const options = { ref: "main", source: join(dirname(fileURLToPath(import.meta.url)), "..") };
  const rest = [];
  const flags = ["--ref", "--list", "--source", "--author-name", "--author-email"];
  for (let i = 0; i < argv.length; i += 1) {
    const flag = argv[i];
    if (flags.includes(flag)) {
      if (argv[i + 1] === undefined) throw new Usage(`${flag} needs a value`);
      options[flag.slice(2)] = argv[i + 1];
      i += 1;
    } else if (flag.startsWith("--")) throw new Usage(`unknown flag ${flag}`);
    else rest.push(flag);
  }
  if (rest.length !== 1) throw new Usage("one output folder");
  const name = options["author-name"];
  const email = options["author-email"];
  if (name === undefined || email === undefined) throw new Usage("--author-name and --author-email are required: the commit never takes the source's git config");
  if (name.trim() === "" || /[\n<>]/.test(name)) throw new Usage("--author-name: one line, with no < or >");
  if (!new RegExp(`^[A-Za-z0-9._+-]+@${NOREPLY_DOMAIN.replaceAll(".", "\\.")}$`).test(email)) throw new Usage(`--author-email must be a GitHub noreply address, <id>+<login>@${NOREPLY_DOMAIN}`);
  if (options.ref.startsWith("-")) throw new Usage(`--ref ${options.ref}: a ref never starts with -`);
  options.author = { name, email };
  options.out = resolve(rest[0]);
  options.source = resolve(git(resolve(options.source), ["rev-parse", "--show-toplevel"]).trim());
  options.list ??= join(options.source, "fresh-repo.local.json");
  return options;
}

function readJson(path, what) {
  try {
    return JSON.parse(readFileSync(path, "utf8"));
  } catch (error) {
    throw new Usage(`${what} ${path} is not valid JSON: ${error.message}`);
  }
}

/** The untracked list: the real `names` to stop on, and nothing else (P5-R18). */
export function readList(path) {
  if (!existsSync(path)) throw new Stop(`no list at ${path}: write one (fresh-repo.local.example.json), {"names": []} at least`);
  const list = readJson(path, "the list");
  const extra = Object.keys(list).filter((key) => key !== "names");
  if (extra.length > 0) throw new Usage(`the list ${path} holds only "names"; ${extra.join(", ")}: made-up values go in the tracked ${ALLOW_FILE}`);
  const names = list.names ?? [];
  if (!Array.isArray(names) || names.some((name) => typeof name !== "string" || name.trim() === "")) throw new Usage("names: a list of non-empty strings");
  return names;
}

/** The tracked allow file: `allow` `[{rule, text, files?, why}]` and `binaries` `[{path, sha256, why}]`. */
export function readAllow(out) {
  const path = join(out, ALLOW_FILE);
  if (!existsSync(path)) throw new Stop(`no ${ALLOW_FILE} in the tree: it lists the made-up values and the binaries`);
  const file = readJson(path, "the allow file");
  const allow = file.allow ?? [];
  const binaries = file.binaries ?? [];
  const why = (entry) => typeof entry.why === "string" && entry.why.trim() !== "";
  if (!Array.isArray(allow) || !Array.isArray(binaries)) throw new Usage(`${ALLOW_FILE}: allow and binaries are lists`);
  for (const entry of allow) {
    if (!RULE_IDS.includes(entry.rule)) throw new Usage(`${ALLOW_FILE}: unknown rule ${JSON.stringify(entry.rule)} (${RULE_IDS.join(", ")})`);
    if (typeof entry.text !== "string" || entry.text === "") throw new Usage(`${ALLOW_FILE}: each entry needs the hit's exact text`);
    if (entry.files !== undefined && !(Array.isArray(entry.files) && entry.files.every((glob) => typeof glob === "string"))) throw new Usage(`${ALLOW_FILE}: files is a list of globs`);
    if (!why(entry)) throw new Usage(`${ALLOW_FILE}: ${JSON.stringify(entry.text)} needs its reason (why)`);
    if (entry.rule === "private-slug" && entry.files === undefined) throw new Usage(`${ALLOW_FILE}: a private-slug entry lists its files: it never passes the login everywhere`);
  }
  for (const entry of binaries) {
    if (typeof entry.path !== "string" || !/^[0-9a-f]{64}$/.test(entry.sha256 ?? "") || !why(entry)) throw new Usage(`${ALLOW_FILE}: each binary needs path, sha256 (64 hex) and why`);
  }
  return { allow, binaries };
}

/** `owner/name` of the source's origin, from its URL (read, never fetched). */
function privateSlug(source) {
  const url = sh("git", ["remote", "get-url", "origin"], { cwd: source, env: GIT_ENV }).stdout.trim();
  const slug = url.match(/[:/]([^/:]+)\/([^/]+?)(?:\.git)?\/?$/);
  if (!slug) throw new Stop("the source has no origin URL with an owner and a name: the scan cannot know the private slug");
  return { owner: slug[1], slug: `${slug[1]}/${slug[2]}` };
}

/** The rows of `THIRD_PARTY.md`: `{globs, notice, keep}` from the Files, Notice and In-or-out columns. */
export function thirdParty(text) {
  const rows = [];
  for (const [index, line] of text.split("\n").entries()) {
    const cells = line.split("|").slice(1, -1).map((cell) => cell.trim());
    if (cells.length < 3 || !["in", "out"].includes(cells.at(-1))) continue;
    const ticked = (cell) => [...cell.matchAll(/`([^`]+)`/g)].map((match) => match[1]);
    const globs = ticked(cells[0]);
    if (globs.length === 0) throw new Stop(`THIRD_PARTY.md: a row names no file: ${line}`);
    rows.push({ globs, notice: ticked(cells.at(-2))[0] ?? null, keep: cells.at(-1) === "in", line: index + 1 });
  }
  return rows;
}

function walk(root) {
  const files = [];
  for (const entry of readdirSync(root, { recursive: true, withFileTypes: true })) {
    const path = relative(root, join(entry.parentPath, entry.name)).split(sep).join("/");
    if (path === ".git" || path.startsWith(".git/")) continue;
    if (entry.isSymbolicLink()) throw new Stop(`${path} is a symlink: the public tree holds none`);
    if (entry.isFile()) files.push(path);
  }
  return files.sort();
}

const UTF8 = new TextDecoder("utf-8", { fatal: true });
const LFS_POINTER = Buffer.from("version https://git-lfs.github.com/spec/");

/** A file's text, or null for a binary: a NUL in its head, gzip, an LFS pointer, or bytes that are not UTF-8. */
function readText(path) {
  const bytes = readFileSync(path);
  if (bytes.subarray(0, 8000).includes(0)) return null;
  if (bytes[0] === 0x1f && bytes[1] === 0x8b) return null;
  if (bytes.subarray(0, LFS_POINTER.length).equals(LFS_POINTER)) return null;
  try {
    return UTF8.decode(bytes);
  } catch {
    return null;
  }
}

function escape(text) {
  return text.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

/** A name's written forms: NFC (a text is compared in NFC), and its JSON and HTML escapes. */
function nameForms(name) {
  const nfc = name.normalize("NFC");
  const forms = new Set([nfc]);
  if (/[^\x00-\x7f]/.test(nfc)) {
    const each = (encode) => [...nfc].map((char) => (char.codePointAt(0) > 0x7f ? encode(char.codePointAt(0)) : char)).join("");
    forms.add(each((code) => `\\u${code.toString(16).padStart(4, "0")}`));
    forms.add(each((code) => `&#${code};`));
    forms.add(each((code) => `&#x${code.toString(16)};`));
  }
  return [...forms];
}

/** The scan's patterns: RULES, each listed name in each form, and the private slug and owner. */
function rulesFor({ names, slug, owner }) {
  return [
    ...RULES,
    ...names.flatMap((name) => nameForms(name).map((form) => ({ id: "name", pattern: new RegExp(escape(form), "gi") }))),
    { id: "private-slug", pattern: new RegExp(`${escape(slug)}|(?<![A-Za-z0-9-])${escape(owner)}(?![A-Za-z0-9-])`, "gi") },
  ];
}

/** Every hit in some lines, numbered from `first`: `{file, line, rule, text, next, excerpt}`. */
function scanText(rules, file, lines, hits, first) {
  lines.forEach((raw, index) => {
    const line = raw.normalize("NFC");
    for (const rule of rules) {
      for (const match of line.matchAll(rule.pattern)) {
        const from = Math.max(0, match.index - 60);
        const next = line[match.index + match[0].length] ?? "";
        hits.push({ file, line: index + first, rule: rule.id, text: match[0], next, excerpt: line.slice(from, match.index + match[0].length + 60).trim() });
      }
    }
  });
}

/**
 * A binary's bytes as text: UTF-8, and UTF-16LE and UTF-16BE at both byte offsets, each in NFC and
 * lower case, so a name matches in NFC or NFD and in any case of any letter.
 */
function binaryTexts(bytes) {
  const texts = [bytes.toString("utf8")];
  for (const offset of [0, 1]) {
    const part = bytes.subarray(offset, offset + ((bytes.length - offset) & ~1));
    texts.push(part.toString("utf16le"), Buffer.from(part).swap16().toString("utf16le"));
  }
  return texts.map((text) => text.normalize("NFC").toLowerCase());
}

/** Every hit in the tree, and the binaries found; a binary's names are searched in its bytes. */
export function scan(out, files, terms) {
  const rules = rulesFor(terms);
  const hits = [];
  const binaries = [];
  const binaryTerms = [...terms.names.map((name) => ({ rule: "name", term: name })), { rule: "private-slug", term: terms.slug }, { rule: "private-slug", term: terms.owner }];
  for (const file of files) {
    // Line 0 is the file's path.
    scanText(rules, file, [file], hits, 0);
    const text = readText(join(out, file));
    if (text !== null) {
      scanText(rules, file, text.split("\n"), hits, 1);
      continue;
    }
    const bytes = readFileSync(join(out, file));
    binaries.push({ path: file, sha256: createHash("sha256").update(bytes).digest("hex"), size: bytes.length });
    const texts = binaryTexts(bytes);
    for (const { rule, term } of binaryTerms) {
      const wanted = term.normalize("NFC").toLowerCase();
      if (texts.some((text) => text.includes(wanted))) hits.push({ file, line: "binary", rule, text: term, next: "", excerpt: "(in the file's bytes)" });
    }
  }
  return { hits, binaries };
}

/** Whether an address's domain is reserved by RFC 2606 or RFC 6761. */
function reservedAddress(address) {
  const domain = address.slice(address.lastIndexOf("@") + 1).toLowerCase();
  return RESERVED_DOMAINS.some((reserved) => domain === reserved || domain.endsWith(`.${reserved}`)) || RESERVED_TLDS.includes(domain.split(".").at(-1));
}

/** What passes a hit: `{by, entry}`, else null. Only an exact text passes (P5-R18). */
export function allowedBy(hit, allow, notices) {
  const notice = notices.get(hit.file);
  if (NOTICE_RULES.includes(hit.rule) && notice && (notice === "all" || notice.has(hit.line))) return { by: "a licence notice, in its own file or row (P5-C4)", entry: null };
  if (hit.rule === "email" && reservedAddress(hit.text)) return { by: "reserved: an RFC 2606 or RFC 6761 domain", entry: null };
  if (hit.rule === "email" && hit.text.toLowerCase().startsWith("git@") && hit.next === ":") return { by: "reserved: the start of a git remote address", entry: null };
  // The allow file names each entry's text (JSON-escaped): there, the entry passes whatever its `files` say.
  const inList = hit.file === ALLOW_FILE;
  const same = (item) => [item.text, ...(inList ? [JSON.stringify(item.text).slice(1, -1)] : [])].some((text) => text.toLowerCase() === hit.text.toLowerCase());
  const entry = allow.find((item) => item.rule === hit.rule && same(item) && (inList || item.files === undefined || matches(item.files, hit.file)));
  return entry ? { by: `${ALLOW_FILE}: ${entry.why}`, entry } : null;
}

/** The left-out paths that the public `.gitignore` ignores: a file may name those (P5-R19). */
function ignoredLeftOut(out) {
  const lines = readFileSync(join(out, ".gitignore"), "utf8").split("\n").map((line) => line.trim());
  return LEFT_OUT.filter((path) => [path, `${path}/`, `/${path}`, `/${path}/`].some((form) => lines.includes(form)));
}

/** The doc links: relative Markdown links resolve, and no file outside history names a left-out path. */
export function docLinks(out, files, ours) {
  const problems = [];
  const ignored = ignoredLeftOut(out);
  const named = LEFT_OUT.filter((path) => !ignored.includes(path));
  const leftOut = named.length === 0 ? null : new RegExp(`(?:^|[^A-Za-z0-9_/.-])(?:${named.map((path) => escape(`${path}/`)).join("|")})`);
  for (const file of files) {
    const text = readText(join(out, file));
    if (text === null) continue;
    const lines = text.split("\n");
    if (leftOut && file !== ".gitignore" && !HISTORY.some((folder) => file.startsWith(folder))) {
      lines.forEach((line, index) => {
        if (leftOut.test(line)) problems.push(`${file}:${index + 1}: a left-out path: ${line.trim().slice(0, 160)}`);
      });
    }
    // Others' files (THIRD_PARTY.md) keep their own examples: their links are not checked.
    if (!file.endsWith(".md") || !ours(file)) continue;
    let fenced = false;
    lines.forEach((line, index) => {
      if (/^\s*(```|~~~)/.test(line)) fenced = !fenced;
      if (fenced) return;
      for (const match of line.matchAll(/\]\(<?([^)\s>]+)>?(?:\s+"[^"]*")?\)/g)) {
        const target = match[1];
        if (/^[a-z][a-z0-9+.-]*:/i.test(target) || target.startsWith("#")) continue;
        const path = decodeURIComponent(target.split("#")[0].split("?")[0]);
        const full = path.startsWith("/") ? join(out, path) : join(out, dirname(file), path);
        const inside = !relative(out, normalize(full)).startsWith("..");
        if (!inside || !existsSync(full)) problems.push(`${file}:${index + 1}: a broken link: ${target}`);
      }
    });
  }
  return problems;
}

function prepare(out, source) {
  if (existsSync(out) && readdirSync(out).length > 0) throw new Usage(`${out} is not empty`);
  if (!relative(source, out).startsWith("..") && !isAbsolute(relative(source, out))) throw new Usage(`${out} is inside the source repository`);
  mkdirSync(out, { recursive: true });
}

/** The ref as a commit id; a ref that is not a commit is a usage error. */
function resolveRef(source, ref) {
  const result = sh("git", ["rev-parse", "--verify", "--quiet", "--end-of-options", `${ref}^{commit}`], { cwd: source, env: GIT_ENV });
  if (result.status !== 0) throw new Usage(`--ref ${ref} is not a commit of ${source}`);
  return result.stdout.trim();
}

/**
 * Step 1: the commit's blobs, written raw. `git cat-file` runs no filter and no `export-subst`, and
 * with no lazy fetch it reads only objects on disk (`git archive` runs the smudge filters, and an LFS
 * filter may download). A symlink or a submodule stops the run.
 */
function extract(out, source, sha) {
  const entries = git(source, ["ls-tree", "-r", "-z", "--full-tree", sha])
    .split("\0")
    .filter(Boolean)
    .map((line) => {
      const tab = line.indexOf("\t");
      const [mode, type, oid] = line.slice(0, tab).split(" ");
      return { mode, type, oid, path: line.slice(tab + 1) };
    })
    .filter((entry) => !LEFT_OUT.some((path) => entry.path === path || entry.path.startsWith(`${path}/`)));
  for (const entry of entries) {
    if (entry.path.startsWith("/") || entry.path.includes("\\")) throw new Stop(`${JSON.stringify(entry.path)}: an absolute path or a backslash: the public tree holds none`);
    const bad = entry.path.split("/").find((part) => ["", ".", ".."].includes(part) || part.toLowerCase() === ".git");
    if (bad !== undefined) throw new Stop(`${JSON.stringify(entry.path)}: the path part ${JSON.stringify(bad)} would write outside the folder or into .git`);
    if (entry.mode === "120000") throw new Stop(`${entry.path} is a symlink: the public tree holds none`);
    if (entry.type !== "blob") throw new Stop(`${entry.path} is a ${entry.type} (a submodule): the public tree holds none`);
  }
  const batch = sh("git", ["cat-file", "--batch"], { cwd: source, env: GIT_ENV, input: Buffer.from(entries.map((entry) => `${entry.oid}\n`).join("")), encoding: "buffer" });
  if (batch.status !== 0) throw new Stop(`git cat-file failed: ${batch.stderr.toString().trim()}`);
  let at = 0;
  for (const entry of entries) {
    const end = batch.stdout.indexOf(0x0a, at);
    const header = batch.stdout.subarray(at, end).toString();
    const [oid, type, size] = header.split(" ");
    if (oid !== entry.oid || type !== "blob") throw new Stop(`git cat-file: ${entry.path}: ${header}`);
    const bytes = batch.stdout.subarray(end + 1, end + 1 + Number(size));
    at = end + 1 + Number(size) + 1;
    const target = join(out, ...entry.path.split("/"));
    if (relative(out, target).startsWith("..") || isAbsolute(relative(out, target))) throw new Stop(`${entry.path} is outside ${out}`);
    mkdirSync(dirname(target), { recursive: true });
    writeFileSync(target, bytes);
    if (entry.mode === "100755") chmodSync(target, 0o755);
  }
}

/** Step 1's checks on the extracted tree; returns the third-party rows that stay. */
function applyThirdParty(out) {
  const listPath = join(out, "THIRD_PARTY.md");
  if (!existsSync(listPath)) throw new Stop("no THIRD_PARTY.md in the tree: the list of others' files decides which stay out");
  if (!existsSync(join(out, "LICENSE"))) throw new Stop("no LICENSE in the tree");
  const rows = thirdParty(readFileSync(listPath, "utf8"));
  let files = walk(out);
  for (const row of rows.filter((item) => !item.keep)) {
    for (const file of files.filter((path) => matches(row.globs, path))) rmSync(join(out, file));
  }
  files = walk(out);
  for (const row of rows.filter((item) => item.keep)) {
    if (!files.some((path) => matches(row.globs, path))) throw new Stop(`THIRD_PARTY.md: ${row.globs.join(", ")} matches no file: a stale row`);
    if (row.notice === null) continue;
    if (!files.includes(row.notice)) throw new Stop(`THIRD_PARTY.md: ${row.globs.join(", ")} has lost its notice ${row.notice}`);
    if (!NOTICE_NAME.test(basename(row.notice))) throw new Stop(`THIRD_PARTY.md: the notice ${row.notice} is not a licence file (LICENSE, NOTICE, COPYING, *-LICENSE.txt)`);
  }
  for (const path of LEFT_OUT) if (existsSync(join(out, path))) throw new Stop(`${path} is in the tree`);
  return rows.filter((item) => item.keep);
}

function ensureGitignore(out) {
  const path = join(out, ".gitignore");
  const text = existsSync(path) ? readFileSync(path, "utf8") : "";
  if (text.split("\n").includes(LEDGER_IGNORE)) return;
  writeFileSync(path, `${text}${text === "" || text.endsWith("\n") ? "" : "\n"}# The plan ledgers stay local (D19).\n${LEDGER_IGNORE}\n`);
}

/**
 * The commit's metadata, scanned like a file (P5-R20). Line 1, the author name, passes as the user
 * gave it: it is his choice, and LICENSE carries it. On line 2 the noreply address passes, and the
 * owner login passes inside his own `<digits>+<login>` noreply address. Every other hit stops.
 */
function scanMetadata(author, message, terms) {
  const hits = [];
  scanText(rulesFor(terms), "commit metadata", [author.name, author.email, message], hits, 1);
  const ownAddress = new RegExp(`^\\d+\\+${escape(terms.owner)}@${escape(NOREPLY_DOMAIN)}$`, "i").test(author.email);
  return hits.filter((hit) => {
    if (hit.line === 1) return false;
    if (hit.line === 2 && hit.rule === "email" && hit.text === author.email) return false;
    if (hit.line === 2 && hit.rule === "private-slug" && ownAddress && hit.text.toLowerCase() === terms.owner.toLowerCase()) return false;
    return true;
  });
}

function commit(out, author, message) {
  git(out, ["init", "--quiet", "-b", "main"]);
  const ignored = git(out, ["ls-files", "--others", "--ignored", "--exclude-standard"]).split("\n").filter(Boolean);
  if (ignored.length > 0) {
    rmSync(join(out, ".git"), { recursive: true, force: true });
    throw new Stop(`tracked files that the public .gitignore ignores (ignored files never go public):\n${ignored.map((path) => `  ${path}`).join("\n")}`);
  }
  git(out, ["add", "--all"]);
  const env = { ...GIT_ENV, GIT_AUTHOR_NAME: author.name, GIT_AUTHOR_EMAIL: author.email, GIT_COMMITTER_NAME: author.name, GIT_COMMITTER_EMAIL: author.email };
  git(out, ["-c", "core.hooksPath=/dev/null", "-c", "commit.gpgsign=false", "commit", "--quiet", "--no-verify", "--no-gpg-sign", "-m", message], { env });
  return git(out, ["rev-parse", "HEAD"]).trim();
}

export function main(argv) {
  const options = parseArgs(argv);
  const { out, source, author } = options;
  const sha = resolveRef(source, options.ref);
  prepare(out, source);
  const names = readList(options.list);
  const { owner, slug } = privateSlug(source);
  const terms = { names, slug, owner };

  extract(out, source, sha);
  const kept = applyThirdParty(out);
  const { allow, binaries: listedBinaries } = readAllow(out);
  ensureGitignore(out);
  const files = walk(out);

  const { hits, binaries } = scan(out, files, terms);
  const message = `Jarvis, the first public commit (from ${sha.slice(0, 12)})`;
  hits.push(...scanMetadata(author, message, terms));
  // A licence file passes in whole; THIRD_PARTY.md only on the rows of its table.
  const notices = new Map([...NOTICE_FILES, ...kept.map((row) => row.notice).filter((notice) => notice !== null)].map((file) => [file, "all"]));
  notices.set("THIRD_PARTY.md", new Set(thirdParty(readFileSync(join(out, "THIRD_PARTY.md"), "utf8")).map((row) => row.line)));
  const allowed = [];
  const stops = [];
  for (const hit of hits) {
    const pass = hit.file === "commit metadata" ? null : allowedBy(hit, allow, notices);
    if (pass) allowed.push({ ...hit, ...pass });
    else stops.push(hit);
  }
  const problems = [];
  for (const binary of binaries) {
    const listed = listedBinaries.find((entry) => entry.path === binary.path);
    if (!listed) problems.push(`  ${binary.path}: a binary not in ${ALLOW_FILE} (sha256 ${binary.sha256})`);
    else if (listed.sha256 !== binary.sha256) problems.push(`  ${binary.path}: a binary whose SHA-256 is ${binary.sha256}, not the listed ${listed.sha256}`);
  }
  const at = (hit) => `${hit.file}:${hit.line}: ${hit.rule}: ${hit.text}  | ${hit.excerpt.slice(0, 160)}`;
  for (const hit of allowed) console.log(`allowed ${at(hit)}  (${hit.by})`);
  for (const entry of allow.filter((item) => !allowed.some((hit) => hit.entry === item && hit.file !== ALLOW_FILE))) console.log(`note: the allow entry ${JSON.stringify(entry.text)} (${entry.rule}) passed no hit`);
  for (const entry of listedBinaries.filter((item) => !binaries.some((binary) => binary.path === item.path))) console.log(`note: the listed binary ${entry.path} is not in the tree`);
  if (stops.length > 0 || problems.length > 0) {
    const counts = Object.entries(Object.groupBy(stops, (hit) => `${hit.rule}: ${hit.text}`)).map(([key, group]) => `  ${group.length}× ${key}`);
    const parts = [];
    if (stops.length > 0) parts.push(`the scan stops on ${stops.length} hits:\n${stops.map((hit) => `  ${at(hit)}`).join("\n")}\nBy text:\n${counts.join("\n")}`);
    if (problems.length > 0) parts.push(`${problems.length} binary problems:\n${problems.join("\n")}`);
    throw new Stop(parts.join("\n"));
  }

  const ours = (file) => !kept.some((row) => matches(row.globs, file));
  const links = docLinks(out, files, ours);
  if (links.length > 0) throw new Stop(`the doc links gate fails:\n${links.map((line) => `  ${line}`).join("\n")}`);

  const made = commit(out, author, message);
  // On Windows `npm` is `npm.cmd`, a batch file that only a shell runs; the line is fixed text, so the shell reads nothing from outside.
  const gate = process.platform === "win32"
    ? sh("npm test", [], { cwd: out, shell: true, stdio: ["ignore", "inherit", "inherit"] })
    : sh("npm", ["test"], { cwd: out, stdio: ["ignore", "inherit", "inherit"] });
  if (gate.status !== 0) throw new Stop(`the public tree's root npm test failed (exit ${gate.status}) in ${out}: the commit ${made} stays for a look, unfit to publish`);
  const size = files.reduce((sum, file) => sum + statSync(join(out, file)).size, 0);
  for (const binary of binaries) console.log(`binary ${binary.path} (${binary.size} bytes, listed)`);
  console.log(`ready to read: ${out}\n  ${files.length} files (${binaries.length} binaries), ${(size / 1024 / 1024).toFixed(1)} MiB, one commit ${made} by ${author.name} <${author.email}>`);
  console.log(`  ${allowed.length} allowed hits; no remote; nothing pushed`);
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  try {
    main(process.argv.slice(2));
  } catch (error) {
    if (error instanceof Usage) {
      console.error(`usage: node scripts/fresh-repo.mjs <out> --author-name <name> --author-email <login>@${NOREPLY_DOMAIN} [--ref <rev>] [--list <file>] [--source <repo>]\n${error.message}`);
      process.exit(2);
    }
    if (error instanceof Stop) {
      console.error(`stopped: ${error.message}`);
      process.exit(1);
    }
    throw error;
  }
}
