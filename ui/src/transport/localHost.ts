import type { HostView } from "../protocol/generated/HostView";

/**
 * The local host the engine always lists (1b §1, First start), as the fake engine's helper would
 * report it: connected, its tools probed and logged in, one clone in its one clone folder. A module
 * of its own, with no fixture JSON, so the e2e sweep builds more hosts from it.
 */
export const LOCAL_HOST: HostView = {
  name: "This machine",
  kind: { type: "local" },
  settings: { claudePath: null, ghPath: null, cloneRoots: ["/home/reviewer-a/Repositories"], qaAddress: null, agentsAtOnce: 2, agents: true, buildsAtOnce: null, callsAtOnce: 4 },
  state: { type: "ok" },
  probe: {
    claude: { path: "/home/reviewer-a/.local/bin/claude", version: "2.1.316 (Claude Code)" },
    gh: { path: "/usr/bin/gh", version: "gh version 2.98.0" },
    git: { path: "/usr/bin/git", version: "git version 2.51.0" },
    home: "/home/reviewer-a",
    apiKey: false,
  },
  auth: { claude: { loggedIn: true, account: null }, gh: { loggedIn: true, login: "reviewer-a" } },
  clones: [{ repo: "acme/demo", path: "/home/reviewer-a/Repositories/demo" }],
  cloneRoots: [{ path: "/home/reviewer-a/Repositories", found: true }],
  cloneFolder: "/home/reviewer-a/Repositories",
  system: "Linux",
  awaited: false,
  actions: [],
  account: { kind: "none" },
};
