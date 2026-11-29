// The real ssh host's harness (`ci/ssh-host/`), checked with no docker and no sshd: the scratch ssh
// config, the container's arguments, the cut, the hand steps, and what the image may hold (R21).
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

import {
  ALIAS,
  asUserArgs,
  CLAUDE_JSON,
  CONTAINER,
  CREDENTIALS,
  CUT_ARGS,
  dockerBuildArgs,
  dockerRunArgs,
  GH_HOSTS,
  handSteps,
  harnessFiles,
  HOME,
  hostLogins,
  IMAGE,
  loginMode,
  loginWords,
  NETWORK,
  remoteClaudeArgs,
  remoteClone,
  RESTORE_ARGS,
  sshConfigText,
  VOLUME,
} from "./ssh-host/run.mjs";

const DOCKERFILE = readFileSync(new URL("./ssh-host/Dockerfile", import.meta.url), "utf8");
const ENTRYPOINT = readFileSync(new URL("./ssh-host/entrypoint.sh", import.meta.url), "utf8");

test("the scratch ssh config names the container on loopback as me, with this run's key alone and its own known_hosts", () => {
  // A folder on this machine, so in its own separators.
  const scratch = join("/srv", "scratch");
  const files = harnessFiles(scratch);
  assert.equal(
    sshConfigText({ port: 40222, key: files.key, knownHosts: files.knownHosts }),
    [
      `Host ${ALIAS}`,
      "  HostName 127.0.0.1",
      "  Port 40222",
      "  User me",
      `  IdentityFile "${join(scratch, "id_ed25519")}"`,
      "  IdentitiesOnly yes",
      "  IdentityAgent none",
      `  UserKnownHostsFile "${join(scratch, "known_hosts")}"`,
      "",
    ].join("\n"),
  );
  assert.deepEqual(Object.keys(files).toSorted(), ["config", "key", "knownHosts", "publicKey", "scratch", "state"]);
  assert.ok(Object.values(files).every((path) => path.startsWith(scratch)), "every file of a run is in its scratch folder");
});

test("the container is on its own network, published on loopback only, its home is the volume, and the public key is the one value it gets", () => {
  const args = dockerRunArgs({ port: 40222, publicKey: "ssh-ed25519 AAAA jarvis-ssh-host" });
  assert.deepEqual(args, [
    "run",
    "--detach",
    "--name",
    CONTAINER,
    "--network",
    NETWORK,
    "--publish",
    "127.0.0.1:40222:22",
    "--volume",
    `${VOLUME}:${HOME}`,
    "--env",
    "AUTHORIZED_KEY=ssh-ed25519 AAAA jarvis-ssh-host",
    IMAGE,
  ]);
});

test("the logins are bound one file each, claude's credentials read-write and gh's hosts.yml read-only, and me gets this user's uid and gid", () => {
  const logins = { credentials: "/home/u/.claude/.credentials.json", hosts: "/home/u/.config/gh/hosts.yml" };
  const args = dockerRunArgs({ port: 40222, publicKey: "k", logins });
  assert.deepEqual(args.slice(args.indexOf("--mount"), args.indexOf("--env")), [
    "--mount",
    `type=bind,source=/home/u/.claude/.credentials.json,target=${CREDENTIALS}`,
    "--mount",
    `type=bind,source=/home/u/.config/gh/hosts.yml,target=${GH_HOSTS},readonly`,
  ]);
  assert.deepEqual([CREDENTIALS, GH_HOSTS], ["/home/me/.claude/.credentials.json", "/home/me/.config/gh/hosts.yml"]);
  assert.ok(!dockerRunArgs({ port: 1, publicKey: "k" }).includes("--mount"), "--copy binds nothing");
  assert.throws(() => dockerRunArgs({ port: 1, publicKey: "k", logins: { ...logins, hosts: "/a,b/hosts.yml" } }), /comma .* up --copy/);
  const build = dockerBuildArgs({ uid: 1234, gid: 5678 });
  assert.deepEqual(build.slice(0, 7), ["build", "--tag", IMAGE, "--build-arg", "ME_UID=1234", "--build-arg", "ME_GID=5678"]);
  assert.match(DOCKERFILE, /useradd --uid "\$\{ME_UID\}" --gid "\$\{ME_GID\}"/);
  assert.match(DOCKERFILE, /userdel --remove ubuntu/, "no other name holds the uid");
});

test("the login files are where claude and gh look: CLAUDE_CONFIG_DIR, GH_CONFIG_DIR, XDG_CONFIG_HOME, else the home", () => {
  // This machine's files, so in its own separators.
  assert.deepEqual(hostLogins({}, "/home/u"), { credentials: join("/home/u", ".claude", ".credentials.json"), hosts: join("/home/u", ".config", "gh", "hosts.yml") });
  assert.deepEqual(hostLogins({ CLAUDE_CONFIG_DIR: "/c", XDG_CONFIG_HOME: "/x" }, "/home/u"), { credentials: join("/c", ".credentials.json"), hosts: join("/x", "gh", "hosts.yml") });
  assert.equal(hostLogins({ GH_CONFIG_DIR: "/g", XDG_CONFIG_HOME: "/x" }, "/home/u").hosts, join("/g", "hosts.yml"));
});

test("the cut stops every sshd in the container and the restore starts one; a call as me runs with no shell between", () => {
  assert.deepEqual(CUT_ARGS, ["exec", CONTAINER, "pkill", "-x", "sshd"]);
  assert.deepEqual(RESTORE_ARGS, ["exec", CONTAINER, "/usr/sbin/sshd"]);
  assert.deepEqual(asUserArgs(["cat", "/home/me/.claude.json"]), [
    "exec",
    "--user",
    "me",
    "--env",
    "HOME=/home/me",
    "--env",
    "DISABLE_AUTOUPDATER=1",
    "--workdir",
    "/home/me",
    CONTAINER,
    "cat",
    "/home/me/.claude.json",
  ]);
  assert.equal(remoteClone("owner/sample"), "/home/me/Repositories/sample");
  // The container's claude runs in me's login shell (the token login's env), its arguments as "$@".
  assert.deepEqual(remoteClaudeArgs(["stop", "x; rm -rf ~"]).slice(-7), ["bash", "-lc", 'exec "$@"', "claude", "/home/me/.local/bin/claude", "stop", "x; rm -rf ~"]);
  const ran = spawnSync("bash", ["-c", 'exec "$@"', "claude", "printf", "%s|", "stop", "x; rm -rf ~"], { encoding: "utf8" });
  assert.equal(ran.stdout, "stop|x; rm -rf ~|", "an argument never reads as shell text");
});

test("the hand steps copy the logins only under --copy, 0600 and owned by me, clone over https, and name down", () => {
  const logins = { credentials: "/home/u/.claude/.credentials.json", hosts: "/home/u/.config/gh/hosts.yml" };
  const text = handSteps({ config: "/srv/scratch/ssh_config", repo: "owner/sample", login: "copy", logins });
  assert.ok(text.includes(`docker cp /home/u/.claude/.credentials.json jarvis-ssh-host:${CREDENTIALS}`));
  assert.ok(text.includes(`docker cp /home/u/.config/gh/hosts.yml jarvis-ssh-host:${GH_HOSTS}`));
  assert.ok(text.includes(`chown me:me ${CREDENTIALS} ${GH_HOSTS}`));
  assert.ok(text.includes(`chmod 600 ${CREDENTIALS} ${GH_HOSTS}`));
  assert.ok(text.startsWith(`The hand steps (the controller alone; nothing here prints a login). The logins: ${loginWords("copy")}.`));
  // Bound: nothing to copy, and the copy printed as the fallback behind up --copy.
  const bound = handSteps({ config: "/c", repo: "owner/sample", login: "bind", logins });
  assert.match(bound, /2\. The logins: bind-mounted from this machine .*; nothing to copy\./);
  assert.ok(bound.includes(`/home/u/.claude/.credentials.json -> ${CREDENTIALS} (rw)`));
  assert.ok(bound.includes(`/home/u/.config/gh/hosts.yml -> ${GH_HOSTS} (ro)`));
  assert.ok(bound.indexOf("up --copy") < bound.indexOf("docker cp /home/u/.claude"), "the copy only behind the fallback");
  for (const line of text.split("\n").filter((candidate) => candidate.includes("docker exec --user me"))) {
    assert.ok(line.includes("--env DISABLE_AUTOUPDATER=1") || line.includes("gh auth login"), line);
  }
  assert.match(text, /git clone https:\/\/github\.com\/owner\/sample\.git \/home\/me\/Repositories\/sample/);
  assert.match(text, /ssh -F \/srv\/scratch\/ssh_config jarvis-ssh-host "bash -lc 'claude --version && gh auth status && node --version'"/);
  assert.match(text, /removes the container, the volume and the key at its end\n\(on any other outcome: node ci\/ssh-host\/run\.mjs down\)$/);
  assert.doesNotMatch(text, /\bcat\b[^|\n]*credentials/, "no step prints a login");
  assert.match(handSteps({ config: "/c" }), /github\.com\/<owner>\/<name>\.git/, "no entry: a placeholder");
});

test("the login way is up's, kept in its state; the seeded .claude.json holds no credential", () => {
  const dir = mkdtempSync(join(tmpdir(), "jarvis-ssh-state-"));
  try {
    const state = join(dir, "state.json");
    assert.equal(loginMode(state), null, "no run up");
    writeFileSync(state, JSON.stringify({ login: "bind" }));
    assert.equal(loginMode(state), "bind");
    writeFileSync(state, JSON.stringify({ login: "copy" }));
    assert.equal(loginMode(state), "copy");
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
  assert.match(loginWords("bind"), /read-write.*read-only/);
  assert.deepEqual(JSON.parse(CLAUDE_JSON), { hasCompletedOnboarding: true });
});

test("the image holds nothing secret: no host key, no authorized key, no login; key auth only, for me only", () => {
  const copies = DOCKERFILE.split("\n").filter((line) => /^\s*(COPY|ADD)\b/.test(line));
  assert.deepEqual(copies, ["COPY --chmod=755 entrypoint.sh /usr/local/bin/entrypoint.sh"]);
  assert.match(DOCKERFILE, /rm -f \/etc\/ssh\/ssh_host_\*/, "the package's host keys are removed");
  assert.match(DOCKERFILE, /^FROM ubuntu:24\.04@sha256:[0-9a-f]{64}$/m, "the base is pinned by digest");
  assert.match(DOCKERFILE, /echo "\$\{GH_SHA256\}  \/tmp\/gh\.deb" \| sha256sum -c -/, "gh is checked by its SHA-256");
  assert.match(DOCKERFILE, /^ARG NODE_VERSION=24\.\d+\.\d+$/m, "Node 24 LTS, as .nvmrc");
  assert.match(DOCKERFILE, /echo "\$\{NODE_SHA256\}  \/tmp\/node\.tar\.xz" \| sha256sum -c -/, "Node is checked by its SHA-256");
  for (const line of ["PasswordAuthentication no", "KbdInteractiveAuthentication no", "PermitRootLogin no", "AuthorizedKeysFile /etc/ssh/authorized_keys/%u", "AllowUsers me"]) {
    assert.ok(DOCKERFILE.includes(`'${line}'`), line);
  }
  const instructions = DOCKERFILE.split("\n").filter((line) => !line.startsWith("#")).join("\n");
  assert.doesNotMatch(instructions, /credentials|hosts\.yml|claude\.json/, "no instruction names a login file");
  assert.match(ENTRYPOINT, /^ssh-keygen -A$/m, "this run's host keys, made at start");
  assert.match(ENTRYPOINT, /AUTHORIZED_KEY/);
  assert.match(ENTRYPOINT, /^\/usr\/sbin\/sshd$/m, "sshd as a daemon, so a cut leaves the container up");
  assert.match(ENTRYPOINT, /^exec sleep infinity$/m);
});
