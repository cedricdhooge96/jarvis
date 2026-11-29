#!/usr/bin/env node
// The real `ssh` host of the on-demand try (`JARVIS_ACCEPTANCE=ssh`, design 2026-11-09 remote §6):
// a Docker container running sshd (`ci/ssh-host/Dockerfile`) on 127.0.0.1, reached through a
// scratch ssh config under `target/ssh-host/` with this run's own key. The controller alone runs
// it, never an implementer or CI: the container gets the user's logins (R21).
//
//   node ci/ssh-host/run.mjs up [--copy]  build the image (`me` with this user's uid and gid), make the
//                                      key, the network, the volume and the container, write the
//                                      scratch ssh config, print the hand steps
//   node ci/ssh-host/run.mjs steps     print the hand steps again, with the login way in use
//   node ci/ssh-host/run.mjs cut       stop every sshd in the container (the try's cut)
//   node ci/ssh-host/run.mjs restore   start sshd again
//   node ci/ssh-host/run.mjs down      remove the container, the network, the volume and the key;
//                                      idempotent. `e2e-app/wdio.conf.mjs` runs it at the end of every
//                                      `JARVIS_ACCEPTANCE=ssh` run, so R21 never rests on a hand step
//
// The logins (the user's ruling): `up` bind-mounts this user's `claude` credentials file read-write
// and `gh`'s `hosts.yml` read-only, one file each, at their places in `me`'s home, so a token
// refresh on either side lands in the same file and the volume holds no credential. `me` has this
// user's uid and gid, so the 0600 files read. `--copy` is the fallback where a bind cannot work: no
// mount, and `steps` prints the `docker cp` of each file into the volume, which `down` removes.
//
// The app reaches the alias through a wrapper `ssh` that adds `-F <scratch config>`
// (`e2e-app/scenarios.mjs`'s `acceptanceSsh`): the user's `~/.ssh/config` and `known_hosts` are
// never read or written. This file runs no `claude` and no `gh`, and never reads a login file:
// docker mounts them, or the printed steps copy them.
import { execFileSync } from "node:child_process";
import { chmodSync, existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { createServer } from "node:net";
import { homedir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const HERE = dirname(fileURLToPath(import.meta.url));
const REPO = join(HERE, "..", "..");

/** The image `up` builds from this folder. */
export const IMAGE = "jarvis-ssh-host:local";
/** The container, the volume at the user's home in it, and the ssh alias the app adds. */
export const CONTAINER = "jarvis-ssh-host";
export const VOLUME = "jarvis-ssh-home";
/** The container's own network: no other container shares it. */
export const NETWORK = "jarvis-ssh-net";
export const ALIAS = "jarvis-ssh-host";
/** The user the app logs in as, and its home (the volume). */
export const USER = "me";
export const HOME = "/home/me";
/** Where the container's `claude` is: the native build the controller copies in. */
export const REMOTE_CLAUDE = `${HOME}/.local/bin/claude`;
/** Where the container's `claude` and `gh` find their logins: bound from this machine's, or copied in with `--copy`. */
export const CREDENTIALS = `${HOME}/.claude/.credentials.json`;
export const GH_HOSTS = `${HOME}/.config/gh/hosts.yml`;
/** What `up` seeds as the container's `~/.claude.json`: onboarding done, and nothing else (no credential lives in it). */
export const CLAUDE_JSON = `${JSON.stringify({ hasCompletedOnboarding: true })}\n`;

/** The scratch folder of a run: the key, the ssh config, its own known_hosts and the port. Under `target/`, so gitignored. */
export const SCRATCH = join(REPO, "target", "ssh-host");

/** The files of the scratch folder `scratch`. */
export function harnessFiles(scratch = SCRATCH) {
  return {
    scratch,
    key: join(scratch, "id_ed25519"),
    publicKey: join(scratch, "id_ed25519.pub"),
    config: join(scratch, "ssh_config"),
    knownHosts: join(scratch, "known_hosts"),
    state: join(scratch, "state.json"),
  };
}

/**
 * The scratch ssh config: `alias` is the container on `127.0.0.1:<port>` as {@link USER}, with
 * this run's key alone (no agent key) and a known_hosts of its own. Each `up` makes new host keys,
 * which `StrictHostKeyChecking=accept-new` would refuse against an old entry.
 */
export function sshConfigText({ alias = ALIAS, port, key, knownHosts }) {
  return [
    `Host ${alias}`,
    "  HostName 127.0.0.1",
    `  Port ${port}`,
    `  User ${USER}`,
    `  IdentityFile "${key}"`,
    "  IdentitiesOnly yes",
    "  IdentityAgent none",
    `  UserKnownHostsFile "${knownHosts}"`,
    "",
  ].join("\n");
}

/**
 * This user's `claude` credentials file and `gh` hosts file, where `claude` and `gh` look for them in
 * `env` (`CLAUDE_CONFIG_DIR`, else `~/.claude`; `GH_CONFIG_DIR`, else `$XDG_CONFIG_HOME/gh`, else
 * `~/.config/gh`). Paths only: nothing reads them.
 */
export function hostLogins(env = process.env, home = homedir()) {
  const claude = env.CLAUDE_CONFIG_DIR || join(home, ".claude");
  const gh = env.GH_CONFIG_DIR || (env.XDG_CONFIG_HOME ? join(env.XDG_CONFIG_HOME, "gh") : join(home, ".config", "gh"));
  return { credentials: join(claude, ".credentials.json"), hosts: join(gh, "hosts.yml") };
}

/** The two single-file binds of `logins` ({@link hostLogins}): the credentials read-write (a refresh lands in the one file), `hosts.yml` read-only. */
export function loginMounts({ credentials, hosts }) {
  for (const path of [credentials, hosts]) {
    if (path.includes(",")) {
      throw new Error(`a login path with a comma does not go in a --mount: ${path}; use up --copy`);
    }
  }
  return ["--mount", `type=bind,source=${credentials},target=${CREDENTIALS}`, "--mount", `type=bind,source=${hosts},target=${GH_HOSTS},readonly`];
}

/** `docker build`'s arguments: `me` with this user's `uid` and `gid`, so a bound 0600 login reads. */
export function dockerBuildArgs({ uid, gid }) {
  return ["build", "--tag", IMAGE, "--build-arg", `ME_UID=${uid}`, "--build-arg", `ME_GID=${gid}`, HERE];
}

/**
 * `docker run`'s arguments: its own network, published on loopback only, the volume at {@link HOME},
 * the public key as the one value passed, and with `logins` the login binds ({@link loginMounts}).
 */
export function dockerRunArgs({ port, publicKey, logins = null }) {
  return [
    "run",
    "--detach",
    "--name",
    CONTAINER,
    "--network",
    NETWORK,
    "--publish",
    `127.0.0.1:${port}:22`,
    "--volume",
    `${VOLUME}:${HOME}`,
    ...(logins ? loginMounts(logins) : []),
    "--env",
    `AUTHORIZED_KEY=${publicKey}`,
    IMAGE,
  ];
}

/** The cut: every sshd in the container, the listener and each session's, so the helper gets its stdin EOF (§4.1). */
export const CUT_ARGS = ["exec", CONTAINER, "pkill", "-x", "sshd"];
/** The restore: sshd started again, as the entrypoint starts it. */
export const RESTORE_ARGS = ["exec", CONTAINER, "/usr/sbin/sshd"];

/** `docker exec` as {@link USER} in its home: `argv` runs with no shell between. */
export function asUserArgs(argv, { input = false } = {}) {
  return ["exec", ...(input ? ["--interactive"] : []), "--user", USER, "--env", `HOME=${HOME}`, "--env", "DISABLE_AUTOUPDATER=1", "--workdir", HOME, CONTAINER, ...argv];
}

/** Runs `docker` with `args` (and `input` on its stdin), and returns its stdout. */
export function docker(args, { inherit = false, input = undefined } = {}) {
  return execFileSync("docker", args, { encoding: "utf8", input, stdio: inherit ? "inherit" : [input === undefined ? "ignore" : "pipe", "pipe", "pipe"] });
}

/**
 * The container's `claude` as {@link USER} in its login shell, with the environment the helper's
 * `--login-env` reads (R23): `args` follow as `"$@"`, never as shell text.
 */
export function remoteClaudeArgs(args) {
  return asUserArgs(["bash", "-lc", 'exec "$@"', "claude", REMOTE_CLAUDE, ...args]);
}

/** Runs {@link remoteClaudeArgs}; its stdout. */
export function remoteClaude(args) {
  return docker(remoteClaudeArgs(args));
}

/** `claude agents --json --all` in the container, as rows. */
export function remoteAgentRows() {
  const parsed = JSON.parse(remoteClaude(["agents", "--json", "--all"]));
  return Array.isArray(parsed) ? parsed : (parsed.agents ?? []);
}

/** The text of `path` in the container, read as {@link USER}, or null when it does not read. */
export function remoteFile(path) {
  try {
    return docker(asUserArgs(["cat", path]));
  } catch {
    return null;
  }
}

/** Whether `path` in the container is a non-empty file (`test -s`), as {@link USER}: nothing of it is read. */
export function remoteHasFile(path) {
  try {
    docker(asUserArgs(["test", "-s", path]));
    return true;
  } catch {
    return false;
  }
}

/** `git -C <cwd> <args>` in the container as {@link USER}; its stdout, or null when it fails. */
export function remoteGit(cwd, args) {
  try {
    return docker(asUserArgs(["git", "-C", cwd, ...args]));
  } catch {
    return null;
  }
}

/** Where the hand steps clone `repo` (`owner/name`) in the container: a usual folder the helper scans. */
export function remoteClone(repo) {
  return `${HOME}/Repositories/${repo.split("/")[1]}`;
}

/** How the container got the logins, from `up`'s state: `"bind"`, `"copy"`, or null when no run is up. */
export function loginMode(state = harnessFiles().state) {
  try {
    return JSON.parse(readFileSync(state, "utf8")).login ?? null;
  } catch {
    return null;
  }
}

/** What the record and `steps` say of `mode` ({@link loginMode}). */
export function loginWords(mode) {
  return mode === "bind"
    ? "bind-mounted from this machine (claude's credentials read-write, gh's hosts.yml read-only)"
    : mode === "copy"
      ? "copied into the volume with --copy (0600, owned by me)"
      : "no run is up";
}

/**
 * The steps the controller does by hand after `up`, each a command to paste: the user's native
 * `claude` copied in; the logins, which `login` `"bind"` needs no step for and `"copy"` copies into
 * the volume (R21: never the image, the repo or a log; 0600, owned by {@link USER}), the copy also
 * printed under `"bind"` as the fallback; git's identity, a check over the link, and the clone of
 * `repo`. `alias` and `config` name the scratch ssh config; `logins` this machine's files.
 */
export function handSteps({ alias = ALIAS, config, repo, login = "bind", logins = hostLogins() }) {
  const name = repo ? repo.split("/")[1] : "<name>";
  const slug = repo ?? "<owner>/<name>";
  const asMe = `docker exec --user ${USER} --env HOME=${HOME} --env DISABLE_AUTOUPDATER=1 --workdir ${HOME} ${CONTAINER}`;
  const files = [CREDENTIALS, GH_HOSTS];
  const copy = [
    `   docker cp ${logins.credentials} ${CONTAINER}:${CREDENTIALS}`,
    `   docker cp ${logins.hosts} ${CONTAINER}:${GH_HOSTS}`,
    `   docker exec ${CONTAINER} chown ${USER}:${USER} ${files.join(" ")}`,
    `   docker exec ${CONTAINER} chmod 600 ${files.join(" ")}`,
    "   If gh's check in step 4 finds no login (a keyring login keeps no token in hosts.yml):",
    `   gh auth token | docker exec --interactive --user ${USER} --env HOME=${HOME} ${CONTAINER} gh auth login --with-token`,
  ];
  const loginStep =
    login === "copy"
      ? ["2. The logins, copied into the volume only (the --copy fallback), 0600 and owned by me (R21):", ...copy]
      : [
          `2. The logins: ${loginWords("bind")}; nothing to copy.`,
          `   ${logins.credentials} -> ${CREDENTIALS} (rw)`,
          `   ${logins.hosts} -> ${GH_HOSTS} (ro)`,
          "   Where a bind cannot work (gh's login in a keyring, a token refresh that replaces the file, a login",
          "   elsewhere): node ci/ssh-host/run.mjs down && node ci/ssh-host/run.mjs up --copy, then these instead:",
          ...copy,
        ];
  return [
    `The hand steps (the controller alone; nothing here prints a login). The logins: ${loginWords(login)}.`,
    "",
    "1. The user's native claude, copied in (the same version, no network):",
    `   docker cp -L ~/.local/bin/claude ${CONTAINER}:${REMOTE_CLAUDE}`,
    `   docker exec ${CONTAINER} chown ${USER}:${USER} ${REMOTE_CLAUDE}`,
    "",
    ...loginStep,
    "",
    "3. git's identity for the Worker's commits, and gh as git's credential helper:",
    `   ${asMe} git config --global user.name "$(git config user.name)"`,
    `   ${asMe} git config --global user.email "$(git config user.email)"`,
    `   ${asMe} gh auth setup-git`,
    "",
    "4. A check over the link, in the login shell the helper reads (R23): claude, gh's login, the Node a",
    "   profile's dev server and tests need; then one haiku call:",
    `   ssh -F ${config} ${alias} "bash -lc 'claude --version && gh auth status && node --version'"`,
    `   ${asMe} bash -lc 'claude -p --model haiku "Answer with the one word ok"'`,
    "",
    `5. The test repository, over https, where the helper's scan finds it (${remoteClone(slug)}):`,
    `   ${asMe} git clone https://github.com/${slug}.git ${HOME}/Repositories/${name}`,
    "",
    "Then the try (docs/dev-env.md); the e2e run removes the container, the volume and the key at its end",
    "(on any other outcome: node ci/ssh-host/run.mjs down)",
  ].join("\n");
}

/** A free port on 127.0.0.1, as the kernel hands one out. */
function freePort() {
  return new Promise((done, fail) => {
    const server = createServer();
    server.once("error", fail);
    server.listen(0, "127.0.0.1", () => {
      const { port } = server.address();
      server.close(() => done(port));
    });
  });
}

/** Whether docker knows the `kind` (`container`, `volume`) named `name`. */
function exists(kind, name) {
  try {
    docker([kind, "inspect", name]);
    return true;
  } catch {
    return false;
  }
}

/** The test repository of the `workers` entry of `e2e-app/acceptance.local.json`, or null. */
function workersRepo() {
  try {
    const scope = JSON.parse(readFileSync(join(REPO, "e2e-app", "acceptance.local.json"), "utf8")).workers?.scope;
    return scope?.type === "repo" && typeof scope.repo === "string" ? scope.repo : null;
  } catch {
    return null;
  }
}

/** Waits until sshd answers over the scratch config: `ssh … <alias> true` exits 0. */
function waitForSshd(config) {
  const deadline = Date.now() + 30_000;
  for (;;) {
    try {
      execFileSync("ssh", ["-F", config, "-o", "BatchMode=yes", "-o", "ConnectTimeout=5", "-o", "StrictHostKeyChecking=accept-new", ALIAS, "true"], { stdio: ["ignore", "ignore", "pipe"] });
      return;
    } catch (error) {
      if (Date.now() > deadline) {
        throw new Error(`sshd in ${CONTAINER} does not answer over ${config}: ${String(error.stderr ?? error.message).trim()}`);
      }
      execFileSync("sleep", ["1"]);
    }
  }
}

async function up(args) {
  const unknown = args.filter((arg) => arg !== "--copy");
  if (unknown.length > 0) {
    throw new Error(`up takes only --copy, not ${unknown.join(" ")}`);
  }
  const login = args.includes("--copy") ? "copy" : "bind";
  const logins = hostLogins();
  const files = harnessFiles();
  if (login === "bind") {
    // A missing source would make docker create a folder there: say it instead.
    const missing = Object.values(logins).filter((path) => !existsSync(path));
    if (missing.length > 0) {
      throw new Error(`no login file at ${missing.join(", ")} to bind: log in on this machine, or use up --copy`);
    }
  }
  const stale = [
    existsSync(files.scratch) && files.scratch,
    exists("container", CONTAINER) && `the container ${CONTAINER}`,
    exists("network", NETWORK) && `the network ${NETWORK}`,
    exists("volume", VOLUME) && `the volume ${VOLUME}`,
  ].filter(Boolean);
  if (stale.length > 0) {
    throw new Error(`a run is still up (${stale.join(", ")}): run \`node ci/ssh-host/run.mjs down\` first`);
  }
  docker(dockerBuildArgs({ uid: process.getuid(), gid: process.getgid() }), { inherit: true });
  mkdirSync(files.scratch, { recursive: true, mode: 0o700 });
  execFileSync("ssh-keygen", ["-q", "-t", "ed25519", "-N", "", "-C", CONTAINER, "-f", files.key], { stdio: "inherit" });
  const port = await freePort();
  docker(["network", "create", NETWORK]);
  docker(["volume", "create", VOLUME]);
  docker(dockerRunArgs({ port, publicKey: readFileSync(files.publicKey, "utf8").trim(), logins: login === "bind" ? logins : null }));
  docker(asUserArgs(["sh", "-c", 'umask 077 && cat > "$0"', `${HOME}/.claude.json`], { input: true }), { input: CLAUDE_JSON });
  writeFileSync(files.config, sshConfigText({ port, key: files.key, knownHosts: files.knownHosts }), { mode: 0o600 });
  chmodSync(files.config, 0o600);
  writeFileSync(files.state, `${JSON.stringify({ alias: ALIAS, port, container: CONTAINER, volume: VOLUME, config: files.config, login }, null, 2)}\n`);
  waitForSshd(files.config);
  console.log(`${CONTAINER} is up on 127.0.0.1:${port}, as the alias ${ALIAS} in ${files.config}.\n`);
  console.log(handSteps({ config: files.config, repo: workersRepo(), login, logins }));
}

function steps() {
  const files = harnessFiles();
  if (!existsSync(files.state)) {
    throw new Error("no run is up: run `node ci/ssh-host/run.mjs up` first");
  }
  console.log(handSteps({ config: files.config, repo: workersRepo(), login: loginMode(files.state) }));
}

/**
 * Removes the container (and its binds with it), its network, then the volume (`--copy`'s login
 * copy, R21), then the scratch folder (the key); fails loudly when the volume stays. Idempotent: what is gone already is skipped.
 */
export function down() {
  if (exists("container", CONTAINER)) {
    docker(["rm", "--force", CONTAINER]);
    console.log(`removed the container ${CONTAINER}`);
  }
  if (exists("network", NETWORK)) {
    docker(["network", "rm", NETWORK]);
    console.log(`removed the network ${NETWORK}`);
  }
  if (exists("volume", VOLUME)) {
    docker(["volume", "rm", VOLUME]);
    console.log(`removed the volume ${VOLUME}`);
  }
  if (exists("volume", VOLUME)) {
    throw new Error(`the volume ${VOLUME} is still there and holds the login copy: remove it by hand (docker volume rm ${VOLUME})`);
  }
  rmSync(harnessFiles().scratch, { recursive: true, force: true });
  console.log(`removed ${harnessFiles().scratch} (the key and the ssh config); nothing of the run is left`);
}

let downDone = false;

/**
 * {@link down} once per process, its failure printed and never thrown: `e2e-app/wdio.conf.mjs` calls it
 * from `onComplete` and from the launcher's `exit` (a SIGINT or SIGTERM ends there too), so a try never
 * leaves the login copy behind.
 */
export function downOnce() {
  if (downDone) {
    return;
  }
  downDone = true;
  try {
    down();
  } catch (error) {
    console.error(`ci/ssh-host down failed: ${error.message}; run \`node ci/ssh-host/run.mjs down\``);
  }
}

const COMMANDS = {
  up,
  steps,
  down,
  cut: () => docker(CUT_ARGS),
  restore: () => docker(RESTORE_ARGS),
};

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const command = COMMANDS[process.argv[2]];
  if (!command) {
    console.error(`usage: node ci/ssh-host/run.mjs ${Object.keys(COMMANDS).join("|")}`);
    process.exit(2);
  }
  try {
    await command(process.argv.slice(3));
  } catch (error) {
    console.error(error.message);
    process.exit(1);
  }
}
