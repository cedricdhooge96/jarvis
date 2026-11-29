// The fresh-repository script (D19, P5-R8), on throwaway source repositories with made-up names.
//
// This file must pass the script's own scan when the real tree goes public: each made-up hit and each
// left-out path is joined from its parts at run time, so the text of this file holds none of them.
import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { after, test } from "node:test";
import { fileURLToPath } from "node:url";

const script = join(dirname(fileURLToPath(import.meta.url)), "fresh-repo.mjs");

const folders = [];
after(() => folders.forEach((folder) => rmSync(folder, { recursive: true, force: true })));

function scratch(prefix) {
  const folder = mkdtempSync(join(tmpdir(), prefix));
  folders.push(folder);
  return folder;
}

function git(cwd, ...args) {
  return execFileSync("git", args, { cwd, encoding: "utf8" }).trim();
}

const SUPERPOWERS = [".superpowers", "sdd", "plan", "progress.md"].join("/");
const RUNNERS = ["ci", "runners", "README.md"].join("/");
const ALLOW_FILE = "scripts/fresh-repo.allow.json";
const NOREPLY = ["0+jarvis", "users.noreply.github.com"].join("@");

/** The tracked allow file of a fixture: `{allow, binaries}`. */
const allowFile = (allow = [], binaries = []) => JSON.stringify({ allow, binaries });
const sha256 = (bytes) => createHash("sha256").update(bytes).digest("hex");

const THIRD_PARTY = [
  "# Third-party files",
  "",
  "| Files | What | Source | Licence | Notice | In or out |",
  "| --- | --- | --- | --- | --- | --- |",
  "| `vendor/kit/**` | a kit | upstream | MIT | `vendor/kit/LICENSE` | in |",
  "| `assets/borrowed.bin` | a borrowed file | unknown | not found | none | out |",
  "",
].join("\n");

/** The files of a source repository that passes: change one to make it stop. */
function baseFiles() {
  return {
    "LICENSE": "MIT License\n\nCopyright (c) 2026 Test Person\n",
    "THIRD_PARTY.md": THIRD_PARTY,
    "README.md": "# Demo\n\nSee [the guide](docs/guide.md).\n",
    "docs/guide.md": "# Guide\n\nBack to [the readme](../README.md#demo).\n",
    "package.json": JSON.stringify({ name: "demo", private: true, scripts: { test: "node gate.mjs" } }),
    "gate.mjs": 'import { writeFileSync } from "node:fs";\nwriteFileSync("gate-ran.txt", process.cwd());\n',
    ".gitignore": "node_modules\nprofiles/*.json\ne2e-app/acceptance.local.json\nfresh-repo.local.json\n",
    "src/app.txt": "the app\n",
    "vendor/kit/LICENSE": "MIT License\n\nCopyright (c) 2025 Kit Author\n",
    "vendor/kit/kit.txt": "a kit\n",
    "assets/borrowed.bin": "borrowed\n",
    [ALLOW_FILE]: allowFile(),
    [SUPERPOWERS]: "a ledger\n",
    [RUNNERS]: "the runners\n",
  };
}

/** Writes each file. */
function writeTree(root, files) {
  for (const [path, text] of Object.entries(files)) {
    mkdirSync(dirname(join(root, path)), { recursive: true });
    writeFileSync(join(root, path), text);
  }
}

/** A source repository on `main`, with an origin that names a made-up private slug (never fetched). */
function sourceRepo(change = {}, { untracked = {}, forced = {}, config = {} } = {}) {
  const root = scratch("fresh-src-");
  git(root, "init", "--quiet", "-b", "main");
  git(root, "config", "user.name", "Test Person");
  git(root, "config", "user.email", ["test", "example.invalid"].join("@"));
  git(root, "config", "commit.gpgsign", "false");
  git(root, "remote", "add", "origin", "https://example.invalid/someone/secret-thing.git");
  for (const [key, value] of Object.entries(config)) git(root, "config", key, value);
  const files = { ...baseFiles(), ...change };
  for (const [path, text] of Object.entries(change)) if (text === null) delete files[path];
  writeTree(root, files);
  git(root, "add", "-A", "-f");
  writeTree(root, forced);
  if (Object.keys(forced).length > 0) git(root, "add", "-f", ...Object.keys(forced));
  git(root, "commit", "--quiet", "-m", "history one");
  writeFileSync(join(root, "src", "later.txt"), "a later file\n");
  git(root, "add", "src/later.txt");
  git(root, "commit", "--quiet", "-m", "history two");
  writeTree(root, untracked);
  return root;
}

function listFile(list = { names: [] }) {
  const path = join(scratch("fresh-list-"), "fresh-repo.local.json");
  writeFileSync(path, JSON.stringify(list));
  return path;
}

const AUTHOR = ["--author-name", "Jarvis", "--author-email", NOREPLY];

function run(source, list = listFile(), extra = AUTHOR, env = process.env) {
  const out = join(scratch("fresh-out-"), "public");
  const result = spawnSync(process.execPath, [script, out, "--source", source, "--list", list, ...extra], { encoding: "utf8", env });
  return { ...result, out };
}

function tracked(out) {
  return git(out, "ls-files").split("\n").filter(Boolean).sort();
}

function assertStops(result, ...needles) {
  assert.equal(result.status, 1, `exit 1, got ${result.status}\n${result.stdout}\n${result.stderr}`);
  for (const needle of needles) assert.ok(result.stderr.includes(needle), `stderr names ${needle}:\n${result.stderr}`);
  assert.ok(!existsSync(join(result.out, ".git")), "a stopped run makes no commit");
}

test("fresh_repo_has_one_commit_of_tracked_files", () => {
  const source = sourceRepo({}, { untracked: { "notes.txt": "not tracked\n" } });
  const result = run(source);
  assert.equal(result.status, 0, result.stderr);
  assert.equal(git(result.out, "rev-list", "--count", "HEAD"), "1");
  assert.equal(git(result.out, "branch", "--show-current"), "main");
  assert.deepEqual(tracked(result.out), [
    ".gitignore", "LICENSE", "README.md", "THIRD_PARTY.md", "docs/guide.md", "gate.mjs", "package.json",
    ALLOW_FILE, "src/app.txt", "src/later.txt", "vendor/kit/LICENSE", "vendor/kit/kit.txt",
  ]);
  assert.ok(!existsSync(join(result.out, "notes.txt")), "an untracked file stays out");
  assert.equal(git(result.out, "remote"), "", "the fresh repository has no remote");
  // The author is the options', never the source's git config.
  assert.equal(git(result.out, "log", "-1", "--format=%an <%ae> %cn <%ce>"), `Jarvis <${NOREPLY}> Jarvis <${NOREPLY}>`);
});

test("fresh_repo_leaves_out_the_ruled_paths", () => {
  const result = run(sourceRepo());
  assert.equal(result.status, 0, result.stderr);
  assert.ok(!existsSync(join(result.out, ".superpowers")));
  assert.ok(!existsSync(join(result.out, "ci", "runners")));
  assert.ok(tracked(result.out).every((path) => !path.startsWith(".superpowers") && !path.startsWith("ci/runners")));
});

test("fresh_repo_never_holds_an_ignored_file", () => {
  const ignored = { "profiles/old.json": "{}\n", "e2e-app/acceptance.local.json": "{}\n", "fresh-repo.local.json": "{}\n" };
  const result = run(sourceRepo({}, { untracked: ignored }));
  assert.equal(result.status, 0, result.stderr);
  for (const path of Object.keys(ignored)) assert.ok(!existsSync(join(result.out, path)), `${path} stays out`);

  // A file tracked by force that the public `.gitignore` ignores stops the run.
  const forced = run(sourceRepo({}, { forced: { "profiles/kept.json": "{}\n" } }));
  assertStops(forced, "profiles/kept.json", "ignored");
});

test("a_listed_name_stops_it_and_names_the_file_and_line", () => {
  const source = sourceRepo({ "src/app.txt": "line one\nmade for Globexcorp's team\n" });
  const result = run(source, listFile({ names: ["globexcorp"] }));
  assertStops(result, "src/app.txt:2", "name");
  // The same name in NFD, and the list's name in NFD, still stop (minor 6).
  const nfd = "Zoé".normalize("NFD");
  assertStops(run(sourceRepo({ "src/app.txt": `by ${nfd}\n` }), listFile({ names: ["Zoé"] })), "src/app.txt:1", "name");
  assertStops(run(sourceRepo({ "src/app.txt": "by Zoé\n" }), listFile({ names: [nfd] })), "src/app.txt:1", "name");
  // A name in a file's path stops too.
  assertStops(run(sourceRepo({ "docs/globexcorp-notes.md": "notes\n" }), listFile({ names: ["globexcorp"] })), "docs/globexcorp-notes.md:0");
});

test("a_secret_pattern_stops_it", () => {
  for (const secret of [`gh${"p"}_${"a1".repeat(15)}`, `github${"_pat_"}${"b2".repeat(15)}`, `sk${"-ant-"}${"c3".repeat(10)}`, `-----BEGIN ${"OPENSSH PRIVATE"} KEY-----`]) {
    const result = run(sourceRepo({ "src/app.txt": `token ${secret}\n` }));
    assertStops(result, "src/app.txt:1", "secret");
  }
});

test("a_home_path_stops_it", () => {
  for (const home of [["", "home", "zed", "src"].join("/"), ["", "Users", "zed", "src"].join("/"), ["C:", "Users", "zed"].join("\\"), ["C:", "", "Users", "", "zed"].join("\\")]) {
    const result = run(sourceRepo({ "src/app.txt": `at ${home}\n` }));
    assertStops(result, "src/app.txt:1", "home-path");
  }
  // With no slash after the name (minor 5).
  for (const line of [`"${["", "home", "zed"].join("/")}"`, `at ${["", "home", "zed"].join("/")}`, `\`${["", "Users", "zed"].join("/")}\``]) {
    assertStops(run(sourceRepo({ "src/app.txt": `${line}\n` })), "src/app.txt:1", "home-path");
  }
  // A name that starts with, or holds, a letter that is not ASCII (minor E).
  assertStops(run(sourceRepo({ "src/app.txt": `at ${["", "home", "éva", "x"].join("/")}\n` })), "src/app.txt:1", "home-path");
  const me = allowFile([{ rule: "home-path", text: ["", "home", "me"].join("/"), why: "made up" }]);
  assertStops(run(sourceRepo({ "src/app.txt": `at ${["", "home", "meé", "x"].join("/")}\n`, [ALLOW_FILE]: me })), "src/app.txt:1", "home-path");
  // A placeholder is not a name.
  assert.equal(run(sourceRepo({ "src/app.txt": `at ${["", "home", "<name>", ""].join("/")}\n` })).status, 0);
});

test("an_email_address_stops_it", () => {
  const result = run(sourceRepo({ "src/app.txt": `mail ${["zed.person", "mailbox.org"].join("@")}\n` }));
  assertStops(result, "src/app.txt:1", "email");
  // An image's density suffix is no address.
  assert.equal(run(sourceRepo({ "src/app.txt": `icon ${["tray", "2x.png"].join("@")}\n` })).status, 0);
});

test("a_ts_net_name_stops_it", () => {
  const result = run(sourceRepo({ "src/app.txt": `ssh ${["box", "tail1234", "ts", "net"].join(".")}\n` }));
  assertStops(result, "src/app.txt:1", "ts-net");
});

test("a_private_ipv4_address_stops_it", () => {
  for (const address of [[10, 1, 2, 3], [172, 20, 0, 9], [192, 168, 1, 20], [100, 101, 7, 8]]) {
    const result = run(sourceRepo({ "src/app.txt": `host ${address.join(".")}\n` }));
    assertStops(result, "src/app.txt:1", "private-ipv4");
  }
  assert.equal(run(sourceRepo({ "src/app.txt": `host ${[127, 0, 0, 1].join(".")} and ${[8, 8, 8, 8].join(".")}\n` })).status, 0);
});

test("the_private_slug_stops_it", () => {
  const slug = ["someone", "secret-thing"].join("/");
  assertStops(run(sourceRepo({ "src/app.txt": `repo ${slug}\n` })), "src/app.txt:1", "private-slug");
  assertStops(run(sourceRepo({ "src/app.txt": "owner @someone\n" })), "src/app.txt:1", "private-slug");
});

test("an_artifact_link_stops_it", () => {
  for (const link of [["claude.ai", "artifact", "Ab12"].join("/"), ["claude.ai", "code", "session_01Ab"].join("/")]) {
    assertStops(run(sourceRepo({ "src/app.txt": `see https://${link}\n` })), "src/app.txt:1", "claude-link");
  }
});

test("an_allowed_hit_passes", () => {
  const link = ["claude.ai", "artifact", "Ab12-cd"].join("/");
  const other = ["claude.ai", "artifact", "Zz99"].join("/");
  const allow = { rule: "claude-link", text: link, files: ["src/*.txt"], why: "the design canvas, read" };
  const result = run(sourceRepo({ "src/app.txt": `see https://${link}\n`, [ALLOW_FILE]: allowFile([allow]) }));
  assert.equal(result.status, 0, result.stderr);
  assert.ok(result.stdout.includes("allowed") && result.stdout.includes("src/app.txt:1"), result.stdout);

  // One exact link passes that link only (R18).
  assertStops(run(sourceRepo({ "src/app.txt": `see https://${other}\n`, [ALLOW_FILE]: allowFile([allow]) })), "src/app.txt:1", other);

  // The allow list passes only the file it names.
  assertStops(run(sourceRepo({ "src/app.txt": `see https://${link}\n`, [ALLOW_FILE]: allowFile([{ ...allow, files: ["docs/*.md"] }]) })), "src/app.txt:1");

  // A third-party licence notice keeps its authors' names and addresses, in that file only (P5-C4, minor 9).
  const author = `Copyright (c) 2025 Globexcorp ${["kit", "globexcorp.org"].join("@")}\n`;
  assert.equal(run(sourceRepo({ "vendor/kit/LICENSE": author }), listFile({ names: ["globexcorp"] })).status, 0);
  assertStops(run(sourceRepo({ "vendor/kit/LICENSE": author, "src/app.txt": "for Globexcorp\n" }), listFile({ names: ["globexcorp"] })), "src/app.txt:1");
});

test("a_notice_pass_is_narrow", () => {
  // In THIRD_PARTY.md a name passes on a row of the table only, never on another line.
  const row = "| `vendor/kit/**` | a kit by Globexcorp | upstream | MIT | `vendor/kit/LICENSE` | in |";
  const onRow = THIRD_PARTY.replace("| `vendor/kit/**` | a kit | upstream | MIT | `vendor/kit/LICENSE` | in |", row);
  assert.equal(run(sourceRepo({ "THIRD_PARTY.md": onRow }), listFile({ names: ["globexcorp"] })).status, 0);
  assertStops(run(sourceRepo({ "THIRD_PARTY.md": `${THIRD_PARTY}\nThanks to Globexcorp.\n` }), listFile({ names: ["globexcorp"] })), "THIRD_PARTY.md:", "name");
  // A private-slug entry must list its files, and passes the login only there.
  const everywhere = allowFile([{ rule: "private-slug", text: "someone", why: "the owner" }]);
  assert.equal(run(sourceRepo({ "src/app.txt": "@someone\n", [ALLOW_FILE]: everywhere })).status, 2);
  const there = allowFile([{ rule: "private-slug", text: "someone", files: ["docs/*.md"], why: "the owner, in the docs" }]);
  assert.equal(run(sourceRepo({ "docs/owner.md": "@someone\n", [ALLOW_FILE]: there })).status, 0);
  assertStops(run(sourceRepo({ "src/app.txt": "@someone\n", [ALLOW_FILE]: there })), "src/app.txt:1", "private-slug");
});

test("an_allowed_hit_must_match_exactly", () => {
  const box = ["box", "tail1234", "ts", "net"].join(".");
  const allow = allowFile([{ rule: "ts-net", text: box, why: "made up" }]);
  assert.equal(run(sourceRepo({ "src/app.txt": `ssh ${box}\n`, [ALLOW_FILE]: allow })).status, 0);
  assertStops(run(sourceRepo({ "src/app.txt": `ssh laptop.${box}\n`, [ALLOW_FILE]: allow })), "src/app.txt:1", "ts-net");
  const home = allowFile([{ rule: "home-path", text: ["", "home", ""].join("/"), why: "too short" }]);
  assertStops(run(sourceRepo({ "src/app.txt": `at ${["", "home", "zed", "x"].join("/")}\n`, [ALLOW_FILE]: home })), "home-path");
  // A text with a backslash passes in the allow file too, where JSON doubles it.
  const windows = ["C:", "", "Users", "", "zed"].join("\\");
  assert.equal(run(sourceRepo({ "src/app.txt": `at ${windows}\n`, [ALLOW_FILE]: allowFile([{ rule: "home-path", text: windows, why: "made up" }]) })).status, 0);
  // Each entry needs its reason.
  assert.equal(run(sourceRepo({ [ALLOW_FILE]: allowFile([{ rule: "ts-net", text: box }]) })).status, 2);
});

test("a_reserved_value_passes_and_is_printed", () => {
  const values = [["zed", "example.com"].join("@"), ["zed", "demo.test"].join("@"), ["zed", "box.invalid"].join("@"), ["zed", "pc.example"].join("@"), ["git", "github.com:someone-else/x.git"].join("@")];
  const result = run(sourceRepo({ "src/app.txt": `${values.join("\n")}\n` }));
  assert.equal(result.status, 0, result.stderr);
  for (const line of [1, 2, 3, 4, 5]) assert.ok(result.stdout.includes(`src/app.txt:${line}`), result.stdout);
  assert.ok(result.stdout.includes("reserved"), result.stdout);
  // `git@host` with no colon after it is an address like any other.
  assertStops(run(sourceRepo({ "src/app.txt": `mail ${["git", "github.com"].join("@")}\n` })), "src/app.txt:1", "email");
});

test("a_binary_file_must_be_listed_by_path_and_hash", () => {
  const png = Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13]);
  assertStops(run(sourceRepo({ "assets/icon.png": png })), "assets/icon.png", "binary");
  const listed = allowFile([], [{ path: "assets/icon.png", sha256: sha256(png), why: "the app icon, made here" }]);
  const passed = run(sourceRepo({ "assets/icon.png": png, [ALLOW_FILE]: listed }));
  assert.equal(passed.status, 0, passed.stderr);
  const wrong = allowFile([], [{ path: "assets/icon.png", sha256: sha256(Buffer.from("other")), why: "stale" }]);
  assertStops(run(sourceRepo({ "assets/icon.png": png, [ALLOW_FILE]: wrong })), "assets/icon.png", "SHA-256");
  // Text that is not UTF-8 is a binary too.
  assertStops(run(sourceRepo({ "src/latin1.txt": Buffer.from([0x63, 0x61, 0x66, 0xe9, 0x0a]) })), "src/latin1.txt", "binary");
});

test("a_name_in_a_listed_binary_stops_it", () => {
  for (const bytes of [
    Buffer.concat([Buffer.from([0, 1, 2]), Buffer.from("made by Globexcorp", "utf8")]),
    Buffer.from("made by Globexcorp\n", "utf16le"),
    Buffer.from("made by Globexcorp\n", "utf16le").swap16(),
  ]) {
    const listed = allowFile([], [{ path: "assets/blob.bin", sha256: sha256(bytes), why: "a test blob" }]);
    assertStops(run(sourceRepo({ "assets/blob.bin": bytes, [ALLOW_FILE]: listed }), listFile({ names: ["globexcorp"] })), "assets/blob.bin", "name");
  }
});

test("a_binary_name_matches_in_any_case_of_any_letter", () => {
  for (const bytes of [Buffer.from([0, 0, ...Buffer.from("by ZOÉ BLAX")]), Buffer.from("by ZOÉ BLAX", "utf16le"), Buffer.from("by zoÉ blax", "utf16le").swap16()]) {
    const listed = allowFile([], [{ path: "assets/blob.bin", sha256: sha256(bytes), why: "a test blob" }]);
    assertStops(run(sourceRepo({ "assets/blob.bin": bytes, [ALLOW_FILE]: listed }), listFile({ names: ["zoé blax"] })), "assets/blob.bin", "name");
  }
});

test("a_gzip_or_lfs_file_is_a_binary", () => {
  const gzip = Buffer.from([0x1f, 0x8b, 0x08, 0x08, 0x41, 0x42, 0x43, 0x44]);
  assertStops(run(sourceRepo({ "assets/data.gz": gzip })), "assets/data.gz", "binary");
  const pointer = "version https://git-lfs.github.com/spec/v1\noid sha256:" + "a".repeat(64) + "\nsize 12\n";
  assertStops(run(sourceRepo({ "assets/big.bin": pointer })), "assets/big.bin", "binary");
});

test("no_filter_runs_and_no_network_is_used", () => {
  const marker = join(scratch("fresh-filter-"), "ran");
  const source = sourceRepo(
    { ".gitattributes": "*.txt filter=demo\n" },
    { config: { "filter.demo.smudge": `sh -c 'touch ${marker}; cat'`, "filter.demo.clean": "cat" } },
  );
  const result = run(source);
  assert.equal(result.status, 0, result.stderr);
  assert.ok(!existsSync(marker), "the source's smudge filter never runs");
});

/** Adds one raw entry to `main`'s root tree with git's low-level commands (`git add` refuses such paths). */
function plantEntry(source, entry) {
  const root = git(source, "ls-tree", "HEAD");
  const tree = execFileSync("git", ["mktree"], { cwd: source, input: `${root}\n${entry}\n`, encoding: "utf8" }).trim();
  const commit = execFileSync("git", ["commit-tree", tree, "-p", "HEAD", "-m", "planted"], { cwd: source, encoding: "utf8" }).trim();
  git(source, "update-ref", "refs/heads/main", commit);
}

function blob(source, text) {
  return execFileSync("git", ["hash-object", "-w", "--stdin"], { cwd: source, input: text, encoding: "utf8" }).trim();
}

function subtree(source, entries) {
  return execFileSync("git", ["mktree"], { cwd: source, input: `${entries.join("\n")}\n`, encoding: "utf8" }).trim();
}

// Windows keeps no tab in a file name, so the name cannot be written there; the public tree is built on Linux.
test("a_path_with_a_tab_or_a_newline_is_kept_whole", { skip: process.platform === "win32" && "Windows keeps no tab in a file name" }, () => {
  const source = sourceRepo();
  const id = blob(source, "tabbed\n");
  plantEntry(source, `100644 blob ${id}\ttab\there.txt`);
  const result = run(source);
  assert.equal(result.status, 0, result.stderr);
  assert.ok(existsSync(join(result.out, "tab\there.txt")), "the whole name is written");
  assert.ok(!existsSync(join(result.out, "tab")));
});

test("extract_refuses_a_path_outside_the_folder", () => {
  for (const [part, needle] of [["..", ".."], [".git", ".git"], [".GIT", ".GIT"], ["a\\b.txt", "backslash"]]) {
    const source = sourceRepo();
    const marker = join(scratch("fresh-escape-"), "fsmonitor-ran");
    const inner = part.endsWith(".txt")
      ? null
      : subtree(source, [`100644 blob ${blob(source, `[core]\n\tfsmonitor = touch ${marker}\n`)}\tconfig`, `100644 blob ${blob(source, "escaped\n")}\tescaped.txt`]);
    plantEntry(source, inner === null ? `100644 blob ${blob(source, "x\n")}\t${part}` : `040000 tree ${inner}\t${part}`);
    const result = run(source);
    assert.equal(result.status, 1, `${part}: ${result.stdout}${result.stderr}`);
    assert.ok(result.stderr.includes(needle), result.stderr);
    assert.ok(!existsSync(join(dirname(result.out), "escaped.txt")), "nothing is written outside the folder");
    assert.ok(!existsSync(marker), "no fsmonitor ran");
  }
});

test("a_symlink_stops_it", () => {
  // Planted as a tree entry (mode 120000), so no file system symlink is made: Windows refuses one without its right.
  const source = sourceRepo();
  plantEntry(source, `120000 blob ${blob(source, "README.md")}\tlink`);
  assertStops(run(source), "link", "symlink");
});

test("the_author_is_a_required_noreply_address", () => {
  const source = sourceRepo();
  const missing = run(source, listFile(), []);
  assert.equal(missing.status, 2, missing.stderr);
  assert.ok(missing.stderr.includes("--author-email"), missing.stderr);
  const personal = run(source, listFile(), ["--author-name", "Jarvis", "--author-email", ["zed", "mailbox.org"].join("@")]);
  assert.equal(personal.status, 2, personal.stderr);
  assert.ok(personal.stderr.includes("users.noreply.github.com"), personal.stderr);
  // The author name passes as the user gave it (R20): it is his choice.
  const named = run(source, listFile({ names: ["globexcorp"] }), ["--author-name", "Globexcorp Bot", "--author-email", NOREPLY]);
  assert.equal(named.status, 0, named.stderr);
  // The owner login passes inside his own `<digits>+<login>` noreply address, and the commit carries it.
  const own = ["123+someone", "users.noreply.github.com"].join("@");
  const login = run(source, listFile(), ["--author-name", "someone", "--author-email", own]);
  assert.equal(login.status, 0, login.stderr);
  assert.equal(git(login.out, "log", "-1", "--format=%an <%ae>"), `someone <${own}>`);
  // Every other metadata hit still stops: a listed name in the address, or the login in another form.
  assertStops(run(source, listFile({ names: ["globexcorp"] }), ["--author-name", "Jarvis", "--author-email", ["5+globexcorp", "users.noreply.github.com"].join("@")]), "commit metadata", "name");
  assertStops(run(source, listFile(), ["--author-name", "Jarvis", "--author-email", ["someone.bot", "users.noreply.github.com"].join("@")]), "commit metadata", "private-slug");
});

test("the_commit_runs_no_hook_and_no_signing", () => {
  const home = scratch("fresh-home-");
  const marker = join(home, "hook-ran");
  writeTree(home, { "hooks/pre-commit": `#!/bin/sh\ntouch ${marker}\n`, ".gitconfig": `[core]\n\thooksPath = ${join(home, "hooks")}\n[commit]\n\tgpgsign = true\n[user]\n\tsigningkey = none\n` });
  chmodSync(join(home, "hooks", "pre-commit"), 0o755);
  const result = run(sourceRepo(), listFile(), AUTHOR, { ...process.env, HOME: home, GIT_CONFIG_GLOBAL: join(home, ".gitconfig") });
  assert.equal(result.status, 0, result.stderr);
  assert.ok(!existsSync(marker), "no hook ran");
  assert.equal(git(result.out, "log", "-1", "--format=%G?"), "N", "the commit is not signed");
});

test("a_bad_ref_or_list_is_a_usage_error", () => {
  const source = sourceRepo();
  const target = join(scratch("fresh-ref-"), "written.tar");
  const dash = run(source, listFile(), [...AUTHOR, "--ref", `--output=${target}`]);
  assert.equal(dash.status, 2, dash.stderr);
  assert.ok(!existsSync(target), "git wrote nothing");
  const badJson = join(scratch("fresh-bad-"), "fresh-repo.local.json");
  writeFileSync(badJson, "{ names: ");
  const bad = run(source, badJson);
  assert.equal(bad.status, 2, bad.stderr);
  assert.ok(bad.stderr.includes(badJson) && !bad.stderr.includes("    at "), bad.stderr);
  // The untracked list holds real names only: allowed hits go in the tracked file (R18).
  assert.equal(run(source, listFile({ names: [], allow: [] })).status, 2);
});

test("the_public_gitignore_holds_superpowers", () => {
  const result = run(sourceRepo({ ".gitignore": "node_modules\n" }));
  assert.equal(result.status, 0, result.stderr);
  const lines = readFileSync(join(result.out, ".gitignore"), "utf8").split("\n");
  assert.ok(lines.includes(`${SUPERPOWERS.split("/")[0]}/`), lines.join("\n"));
});

test("the_public_tree_runs_its_own_gates", () => {
  const passed = run(sourceRepo());
  assert.equal(passed.status, 0, passed.stderr);
  assert.equal(readFileSync(join(passed.out, "gate-ran.txt"), "utf8"), passed.out, "the root npm test ran in the output folder");

  const failing = run(sourceRepo({ "gate.mjs": "process.exit(3);\n" }));
  assert.equal(failing.status, 1);
  assert.ok(failing.stderr.includes("npm test"), failing.stderr);

  // A left-out path that the public `.gitignore` ignores may be named (R19); another stops.
  assert.equal(run(sourceRepo({ "README.md": `# Demo\n\nThe ledger: \`${SUPERPOWERS}\`.\n` })).status, 0);
  assertStops(run(sourceRepo({ "README.md": `# Demo\n\nThe runners: \`${RUNNERS}\`.\n` })), "README.md:3", "left-out path");
  const broken = sourceRepo({ "docs/guide.md": "# Guide\n\nSee [gone](gone.md).\n" });
  assertStops(run(broken), "docs/guide.md:3", "broken link");
});

test("a_third_party_file_marked_out_is_left_out", () => {
  const result = run(sourceRepo());
  assert.equal(result.status, 0, result.stderr);
  assert.ok(!existsSync(join(result.out, "assets", "borrowed.bin")));
  assert.ok(existsSync(join(result.out, "vendor", "kit", "kit.txt")));
});

test("a_third_party_file_keeps_its_notice", () => {
  assertStops(run(sourceRepo({ "vendor/kit/LICENSE": null })), "vendor/kit/LICENSE", "notice");
  // A row whose files are gone is a stale list: it stops too.
  assertStops(run(sourceRepo({ "vendor/kit/kit.txt": null, "vendor/kit/LICENSE": null })), "vendor/kit/**");
  // No list at all stops: the list is how a file stays out.
  assertStops(run(sourceRepo({ "THIRD_PARTY.md": null })), "THIRD_PARTY.md");
});

test("it_never_pushes", () => {
  const text = readFileSync(script, "utf8");
  assert.ok(!/["'`]push["'`]/.test(text), "no git push");
  assert.ok(!/["'`]gh["'`]/.test(text), "no gh");
  assert.ok(!/["'`]remote["'`]\s*,\s*["'`](?:add|set-url)["'`]/.test(text), "no remote added");
  assert.ok(!/["'`]--mirror["'`]|["'`]repo["'`]\s*,\s*["'`]create["'`]/.test(text), "no mirror, no repository made");
});
