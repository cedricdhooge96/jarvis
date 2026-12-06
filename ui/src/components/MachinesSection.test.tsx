import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { StrictMode, useState } from "react";
import { userEvent } from "vitest/browser";
import { afterEach, describe, expect, test } from "vitest";
import "../index.css";
import type { HostCandidate } from "../protocol/generated/HostCandidate";
import type { HostConfig } from "../protocol/generated/HostConfig";
import type { HostTestResult } from "../protocol/generated/HostTestResult";
import type { HostView } from "../protocol/generated/HostView";
import type { Reply } from "../protocol/generated/Reply";
import type { Request } from "../protocol/generated/Request";
import { NO_SHELL_PATH_LINE, STARTED_WITHOUT_SHELL_PATH } from "../model/machines";
import { READ_ONLY_TAG, readOnlyLine } from "../model/role";
import { useSshAdd } from "../hooks/useSshAdd";
import { MachinesSection, type MachinesSectionProps } from "./MachinesSection";
import { atWindow, DESKTOP_WINDOW, PHONE_WINDOW, unmountAll } from "./test-support";

afterEach(unmountAll);

/** The section with its Add SSH step held as App holds it, Settings open. */
function Hosts(props: Omit<MachinesSectionProps, "sshAdd" | "shell">) {
  const sshAdd = useSshAdd({ send: props.send, onNotice: props.onNotice, active: true });
  return <MachinesSection shell={null} {...props} sshAdd={sshAdd} />;
}

/** Opens every shut host card, as a press of each one's toggle. */
function openAll() {
  for (const toggle of document.querySelectorAll<HTMLButtonElement>("[data-action=toggle-host][aria-expanded=false]")) {
    fireEvent.click(toggle);
  }
}

const LOCAL: HostView = {
  name: "This PC",
  kind: { type: "local" },
  settings: { claudePath: "/opt/acme/claude", ghPath: null, cloneRoots: ["/home/reviewer-a/Repositories", "/home/reviewer-a/gone"], qaAddress: null, agentsAtOnce: 2, agents: true, buildsAtOnce: null, callsAtOnce: 4 },
  state: { type: "ok" },
  probe: {
    claude: { path: "/opt/acme/claude", version: "2.1.316 (Claude Code)" },
    gh: { path: "/usr/bin/gh", version: "gh version 2.98.0" },
    git: null,
    home: "/home/reviewer-a",
    apiKey: false,
  },
  auth: { claude: { loggedIn: true, account: null }, gh: { loggedIn: true, login: "reviewer-a" } },
  clones: [{ repo: "acme/demo", path: "/home/reviewer-a/Repositories/demo" }],
  cloneRoots: [
    { path: "/home/reviewer-a/Repositories", found: true },
    { path: "/home/reviewer-a/gone", found: false },
  ],
  cloneFolder: "/home/reviewer-a/Repositories",
  system: "Windows",
  awaited: false,
  actions: [],
  account: { kind: "none" },
};

const DISTRO: HostView = {
  name: "globex",
  kind: { type: "wsl", distro: "globex" },
  settings: { claudePath: null, ghPath: "/usr/local/bin/gh", cloneRoots: ["/home/reviewer-a/src"], qaAddress: null, agentsAtOnce: 2, agents: true, buildsAtOnce: null, callsAtOnce: 4 },
  state: { type: "connecting" },
  probe: null,
  auth: null,
  clones: [],
  cloneRoots: [],
  cloneFolder: null,
  awaited: false,
  actions: [],
  account: { kind: "none" },
};

/** A send that records each request and answers with `answer` (ok by default). */
function recordingSend(answer: (request: Request) => Reply = (request) => ({ req: request.req, ok: true, rev: 2 })) {
  const sent: Request[] = [];
  return {
    sent,
    send: (request: Request) => {
      sent.push(request);
      return Promise.resolve(answer(request));
    },
  };
}

function mount(hosts: HostView[] = [LOCAL, DISTRO], candidates: HostCandidate[] = [], answer?: (request: Request) => Reply) {
  const recorder = recordingSend(answer);
  const notices: (string | null)[] = [];
  render(
    <StrictMode>
      <Hosts role="desktop" hosts={hosts} candidates={candidates} send={recorder.send} onNotice={(text) => notices.push(text)} />
    </StrictMode>,
  );
  openAll();
  return { ...recorder, notices };
}

/** The engine's answer to a `hosts.set`, as the snapshot shows it: kept hosts keep their facts. */
function viewsOf(hosts: readonly HostConfig[], before: readonly HostView[]): HostView[] {
  return hosts.map((config) => ({ ...(before.find((view) => view.name === config.name) ?? DISTRO), ...config }));
}

/** The section over a fake engine: a `hosts.set` comes back as the next snapshot's hosts, as in the HUD. */
function mountLive(initial: HostView[] = [LOCAL, DISTRO], testResult?: HostTestResult) {
  const sent: Request[] = [];
  function Live() {
    const [hosts, setHosts] = useState(initial);
    const send = (request: Request) => {
      sent.push(request);
      if (request.type === "hosts.set") {
        setHosts((before) => viewsOf(request.hosts, before));
      }
      return Promise.resolve<Reply>({ req: request.req, ok: true, rev: 2, ...(request.type === "host.test" ? { result: testResult } : {}) });
    };
    return <Hosts role="desktop" hosts={hosts} candidates={[]} send={send} onNotice={() => {}} />;
  }
  render(
    <StrictMode>
      <Live />
    </StrictMode>,
  );
  openAll();
  return { sent };
}

const rowOf = (name: string) => document.querySelector<HTMLElement>(`[data-host="${name}"]`)!;
const reasons = () => [...document.querySelectorAll<HTMLElement>("[data-part=host-reasons] li")].map((item) => item.textContent);
const hostsSets = (sent: readonly Request[]) => sent.flatMap((request) => (request.type === "hosts.set" ? [request.hosts] : []));

describe("Settings, Machines: the resource panel (board 3.13)", () => {
  test("the switch shows the resource panel in place of the cards, and back", async () => {
    const resources = { resources: [{ kind: "unknown" as const, host: "This PC" }], items: [], callHolds: [], now: 0 };
    render(<Hosts role="remote" hosts={[LOCAL]} candidates={[]} send={recordingSend().send} onNotice={() => {}} resources={resources} />);
    const view = screen.getByRole("radiogroup", { name: "Machines view" });
    expect(within(view).getByRole("radio", { name: "Machine cards" }).getAttribute("aria-checked")).toBe("true");
    expect(document.querySelector("[data-part=resources]")).toBeNull();

    await userEvent.click(within(view).getByRole("radio", { name: /Resources/ }));
    expect(document.querySelector('[data-part=resource-machine][data-machine="This PC"] [data-part=unreachable]')?.textContent).toBe("Jarvis cannot reach this machine");
    expect(document.querySelector("[data-machine=\"This PC\"][data-part=machine-tick]")).toBeNull();
    expect(screen.queryByRole("button", { name: "Re-check all" })).toBeNull();
    expect(screen.getByText("What Jarvis made on each machine, and what it finds there. This panel only reports. It removes nothing.")).toBeTruthy();

    await userEvent.click(within(view).getByRole("radio", { name: /Machine cards/ }));
    expect(document.querySelector("[data-part=resources]")).toBeNull();
    expect(screen.getByRole("button", { name: "Re-check all" })).toBeTruthy();
  });
});

describe("Settings, Machines: the same cards as the first launch (board 3.9)", () => {
  const machine = (name: string) => document.querySelector<HTMLElement>(`[data-machine="${name}"]`)!;

  test("settings_machines_uses_the_same_cards", async () => {
    const box: HostView = { ...LOCAL, name: "build-box", kind: { type: "ssh", alias: "build-box" }, auth: { ...LOCAL.auth!, gh: { loggedIn: false, login: null } } };
    const { sent } = mount([LOCAL, box]);
    // Each machine is a machine card: the tick "agents may run here", its tool rows, agents at once.
    const local = machine("This PC");
    expect((within(local).getByRole("checkbox", { name: "Agents may run on This PC" }) as HTMLInputElement).checked).toBe(true);
    expect(local.textContent).toContain("agents may run here");
    expect(local.querySelector("[data-tool=claude]")!.textContent).toContain("Claude Code 2.1.316signed in");
    expect(local.querySelector("[data-tool=git]")!.textContent).toContain("not installed");
    expect(within(local).getByRole("button", { name: "More agents on This PC" })).toBeTruthy();
    // Then Test, the clone folder and the QA address, in the card.
    expect(within(local).getByRole("button", { name: "Test This PC" })).toBeTruthy();
    expect(within(local).getByRole("textbox", { name: "Clone folder 1 of This PC" })).toBeTruthy();
    expect(within(local).getByRole("textbox", { name: "QA address of This PC" })).toBeTruthy();
    // A tool row's button acts at once.
    await userEvent.click(machine("build-box").querySelector<HTMLElement>("[data-tool=gh] [data-action=tool-button]")!);
    expect(sent.filter((request) => request.type === "tool.signIn")).toEqual([expect.objectContaining({ host: "build-box", tool: "gh" })]);
    // Test runs the machine's eight-step test with its kind and its settings.
    await userEvent.click(within(machine("build-box")).getByRole("button", { name: "Test build-box" }));
    expect(sent.filter((request) => request.type === "host.test")).toEqual([expect.objectContaining({ kind: { type: "ssh", alias: "build-box" }, settings: box.settings })]);
  });

  // Bounded resources (board 3.9, the maintainer's decision): builds at once and model calls at once on each card, sent at once.
  test("a card's builds and model calls at once send hosts.set with the new limits", async () => {
    const { sent } = mount([{ ...LOCAL, buildsAuto: 4 }, DISTRO]);
    const local = machine("This PC");
    expect((within(local).getByRole("spinbutton", { name: "builds at once" }) as HTMLInputElement).value).toBe("Auto (4)");
    await userEvent.click(within(local).getByRole("button", { name: "More builds at once on This PC" }));
    await userEvent.click(within(machine("globex")).getByRole("button", { name: "Fewer model calls at once on globex" }));
    expect(hostsSets(sent).map((hosts) => hosts.map(({ name, settings }) => [name, settings.buildsAtOnce, settings.callsAtOnce]))).toEqual([
      [
        ["This PC", 1, 4],
        ["globex", null, 4],
      ],
      [
        ["This PC", 1, 4],
        ["globex", null, 3],
      ],
    ]);
  });

  test("one card per machine: agents at once on the card; the footer line holds the first clone folder, the QA address and Test; the kind shows once (P1, issue #60)", () => {
    mountShut([LOCAL, DISTRO]);
    const local = machine("This PC");
    const foot = local.querySelector<HTMLElement>("[data-host]")!;
    // No second box: a rule above the footer, no frame of its own.
    expect(getComputedStyle(foot).borderLeftWidth).toBe("0px");
    // P5-R36: a folder in the machine's home reads ~/….
    expect(foot.querySelector("[data-part=clone-folder-fact]")?.textContent).toBe("Clone folder~/Repositories");
    expect(foot.querySelector("[data-part=qa-address-fact]")?.textContent).toBe("QA addressnone");
    // Agents at once is the card's own labelled control (issue #60), not a part of the footer line.
    expect(within(local).getByRole("button", { name: "More agents on This PC" })).toBeTruthy();
    expect(within(foot).queryByRole("button", { name: "More agents on This PC" })).toBeNull();
    expect(within(foot).getByRole("button", { name: "Test This PC" })).toBeTruthy();
    expect(local.querySelector("[data-part=host-kind]")).toBeNull();
    // The kind shows once: the system the engine names (P5-R25).
    expect(local.textContent?.match(/Windows/g)).toHaveLength(1);
    // The fold is for editing only: shut, no field.
    expect(within(local).queryByRole("textbox")).toBeNull();
    // Final review Minor 2: the folder is the engine's (`cloneFolder`, P5-R24), not the first clone folder as set.
    unmountAll();
    mountShut([{ ...LOCAL, settings: { ...LOCAL.settings, cloneRoots: ["/home/reviewer-a", "/srv/code"] }, cloneFolder: "/home/reviewer-a/Repositories" }, DISTRO]);
    expect(machine("This PC").querySelector("[data-part=clone-folder-fact]")?.textContent).toBe("Clone folder~/Repositories");
  });


  test("a tool row that asks the user heads the list with the machines that need you, in gold (P2)", () => {
    const box: HostView = { ...LOCAL, name: "build-box", kind: { type: "ssh", alias: "build-box" }, auth: { ...LOCAL.auth!, gh: { loggedIn: false, login: null } } };
    mount([LOCAL, box]);
    const line = document.querySelector<HTMLElement>("[data-part=hosts-need-you]")!;
    expect(line.textContent).toContain("1 machine needs you: build-box");
    expect(getComputedStyle(line).borderTopColor).toBe("rgb(242, 184, 75)");
  });

  test("an unticked machine in Settings offers no Install, and its tick sends at once", async () => {
    const { sent } = mount([{ ...LOCAL, settings: { ...LOCAL.settings, agents: false }, probe: { ...LOCAL.probe!, claude: null } }]);
    expect(machine("This PC").querySelectorAll("[data-action=tool-button]")).toHaveLength(0);
    // Board 3.9 (P5-R29): Jarvis itself runs here, and its rows stay to show what a tick would find.
    expect(machine("This PC").textContent).toContain("Jarvis runs here. No agents run here, so Jarvis installs nothing here.");
    await userEvent.click(within(machine("This PC")).getByRole("checkbox", { name: "Agents may run on This PC" }));
    expect(hostsSets(sent).at(-1)?.map(({ settings }) => settings.agents)).toEqual([true]);
  });

  test("a machine's Test shows in board 3.9's box: TEST, its steps and the time; the clone sentence only with no clones (parity N4)", async () => {
    const steps = (["reach", "platform", "helper", "clock", "claude", "gh", "logins", "clones"] as const).map((step) => ({ step, ok: true, warn: false, detail: step === "clones" ? "1 clone found" : "ok" }));
    mount([LOCAL], [], (request) => (request.type === "host.test" ? { req: request.req, ok: true, rev: 2, result: { steps, passed: true } } : { req: request.req, ok: true, rev: 2 }));
    await userEvent.click(within(machine("This PC")).getByRole("button", { name: "Test This PC" }));
    const box = await waitFor(() => machine("This PC").querySelector<HTMLElement>("[data-part=host-test]")!);
    expect(box.querySelector("[data-part=test-head]")?.textContent).toMatch(/^Test · 8 steps\d\d:\d\d$/);
    expect(getComputedStyle(box).borderTopColor).toBe("rgb(79, 216, 255)");
    expect(box.querySelector("[data-part=test-verdict-next]")).toBeNull();
  });

  test("the untick of a WSL or SSH machine asks first, as it removes the machine (D4)", async () => {
    const { sent } = mount();
    await userEvent.click(within(machine("globex")).getByRole("checkbox", { name: "Agents may run on globex" }));
    expect(hostsSets(sent)).toEqual([]);
    expect(document.querySelector("[data-part=remove-host-dialog]")?.textContent).toContain("Remove the machine globex?");
  });

  test("a remote device reads the cards with no tick to press and no tool button", () => {
    render(<Hosts role="remote" hosts={[{ ...LOCAL, auth: { ...LOCAL.auth!, gh: { loggedIn: false, login: null } } }]} candidates={[]} send={recordingSend().send} onNotice={() => {}} />);
    expect(document.querySelectorAll("[data-action=tool-button]")).toHaveLength(0);
    expect((within(machine("This PC")).getByRole("checkbox") as HTMLInputElement).disabled).toBe(true);
  });
});

describe("the Hosts section", () => {
  test("shows each host's kind, state, tool paths and clone count", () => {
    mount();
    const local = rowOf("This PC");
    expect(document.querySelector('[data-machine="This PC"]')?.textContent).toContain("· Windows");
    expect(within(local).getByText("connected")).toBeTruthy();
    // Each tool's path, a line of its own (S-b); its version and sign-in are the card's tool row (board 3.9).
    expect([...local.querySelectorAll("dl > div")].map((fact) => [fact.querySelector("dt")?.textContent, fact.querySelector("dd")?.textContent])).toEqual([
      ["claude", "/opt/acme/claude"],
      ["gh", "/usr/bin/gh"],
      ["git", "not found"],
    ]);
    expect(within(local).getByText("1 clone found")).toBeTruthy();
    expect(document.querySelector('[data-machine="globex"]')?.textContent).toContain("· WSL");
    expect(within(rowOf("globex")).getByText("connecting")).toBeTruthy();
    expect(within(local).getByRole<HTMLInputElement>("textbox", { name: "claude path of This PC" }).value).toBe("/opt/acme/claude");
    expect(within(rowOf("globex")).getByRole<HTMLInputElement>("textbox", { name: "gh path of globex" }).value).toBe("/usr/local/bin/gh");
  });

  test("a machine's details list the PATH its helper searched, and a Dock start with no shell PATH is the card's gold line (issue #24)", () => {
    const launchd = ["/usr/bin", "/bin", "/usr/sbin", "/sbin", "/Users/reviewer-a/.local/bin"];
    const dock: HostView = { ...LOCAL, name: "This Mac", system: "macOS", probe: { ...LOCAL.probe!, path: launchd, pathFrom: "own", startedWithoutShellPath: true } };
    const shell: HostView = { ...LOCAL, probe: { ...LOCAL.probe!, path: ["/opt/homebrew/bin", ...launchd], pathFrom: "shell", startedWithoutShellPath: true } };
    mount([dock, shell]);
    // Issue #60: a PATH longer than three folders folds; open, every folder shows.
    for (const name of ["This Mac", "This PC"]) {
      fireEvent.click(within(rowOf(name)).getByRole("button", { name: /^Show all \d+ PATH folders$/ }));
    }
    const folders = (name: string) => [...rowOf(name).querySelectorAll("[data-part=helper-path] dd > span")].map((line) => line.textContent);
    expect(folders("This Mac")).toEqual(launchd);
    expect(folders("This PC")).toEqual(["/opt/homebrew/bin", ...launchd]);
    expect(within(rowOf("This Mac")).getByText(NO_SHELL_PATH_LINE).dataset.part).toBe("path-note");
    expect(within(rowOf("This PC")).getByText(`${STARTED_WITHOUT_SHELL_PATH}: it uses the one your shell gives.`).dataset.part).toBe("path-note");
    const lines = (name: string) => [...document.querySelectorAll(`[data-machine="${name}"] [data-part=path-line]`)].map((line) => line.textContent);
    expect(lines("This Mac")).toEqual([NO_SHELL_PATH_LINE]);
    expect(lines("This PC")).toEqual([]);
  });

  test("no card has Remove: an untick removes a WSL or SSH machine (P5-R27, D4)", () => {
    mount();
    expect(document.querySelector("[data-action=remove-host]")).toBeNull();
  });

  test("editing a clone root sends hosts.set with the whole list", async () => {
    const { sent } = mount();
    const root = within(rowOf("globex")).getByRole("textbox", { name: "Clone folder 1 of globex" });
    await userEvent.clear(root);
    await userEvent.type(root, "/home/reviewer-a/code{Enter}");

    await waitFor(() => expect(hostsSets(sent)).toHaveLength(1));
    expect(hostsSets(sent)[0]).toEqual([
      { name: "This PC", kind: { type: "local" }, settings: LOCAL.settings },
      {
        name: "globex",
        kind: { type: "wsl", distro: "globex" },
        settings: { claudePath: null, ghPath: "/usr/local/bin/gh", cloneRoots: ["/home/reviewer-a/code"], qaAddress: null, agentsAtOnce: 2, agents: true, buildsAtOnce: null, callsAtOnce: 4 },
      },
    ]);
  });

  test("adding a clone folder and clearing an override each send the whole list", async () => {
    const { sent } = mount();
    const local = rowOf("This PC");
    await userEvent.type(within(local).getByRole("textbox", { name: "New clone folder for This PC" }), "/home/reviewer-a/code");
    await userEvent.click(within(local).getByRole("button", { name: "Add a clone folder to This PC" }));
    await waitFor(() => expect(hostsSets(sent)).toHaveLength(1));
    expect(hostsSets(sent)[0]?.[0]?.settings.cloneRoots).toEqual(["/home/reviewer-a/Repositories", "/home/reviewer-a/gone", "/home/reviewer-a/code"]);

    const claude = within(local).getByRole("textbox", { name: "claude path of This PC" });
    await userEvent.clear(claude);
    await userEvent.tab();
    await waitFor(() => expect(hostsSets(sent)).toHaveLength(2));
    expect(hostsSets(sent)[1]?.[0]?.settings.claudePath).toBeNull();
    expect(hostsSets(sent)[1]?.[1]).toEqual({ name: "globex", kind: DISTRO.kind, settings: DISTRO.settings });
  });

  test("an edit sent on blur survives the click that sends the next list", async () => {
    const { sent } = mount();
    const root = within(rowOf("globex")).getByRole("textbox", { name: "Clone folder 1 of globex" });
    await userEvent.clear(root);
    await userEvent.type(root, "/home/reviewer-a/code");
    // No tab: the click blurs the field, which sends first; the reply's snapshot has not come yet.
    await userEvent.click(within(rowOf("globex")).getByRole("button", { name: "Move globex up" }));

    await waitFor(() => expect(hostsSets(sent)).toHaveLength(2));
    const last = hostsSets(sent)[1];
    expect(last?.map((host) => host.name)).toEqual(["globex", "This PC"]);
    expect(last?.[0]?.settings.cloneRoots).toEqual(["/home/reviewer-a/code"]);
  });

  test("an edit sent on blur survives a snapshot that changes only live facts", async () => {
    const recorder = recordingSend();
    const section = (hosts: HostView[]) => (
      <StrictMode>
        <Hosts role="desktop" hosts={hosts} candidates={[]} send={recorder.send} onNotice={() => {}} />
      </StrictMode>
    );
    const view = render(section([LOCAL, DISTRO]));
    openAll();
    const root = within(rowOf("globex")).getByRole("textbox", { name: "Clone folder 1 of globex" });
    await userEvent.clear(root);
    await userEvent.type(root, "/home/reviewer-a/code");
    await userEvent.tab();
    await waitFor(() => expect(hostsSets(recorder.sent)).toHaveLength(1));

    // A snapshot before the edit's commit: new arrays, new live facts, the same saved settings.
    view.rerender(section([{ ...LOCAL, state: { type: "connecting" } }, { ...DISTRO, probe: LOCAL.probe }]));
    await userEvent.click(within(rowOf("globex")).getByRole("button", { name: "Move globex up" }));

    await waitFor(() => expect(hostsSets(recorder.sent)).toHaveLength(2));
    expect(hostsSets(recorder.sent)[1]?.[0]).toEqual({
      name: "globex",
      kind: DISTRO.kind,
      settings: { ...DISTRO.settings, cloneRoots: ["/home/reviewer-a/code"] },
    });
  });

  test("a snapshot holding the first of two pending edits keeps the second for the next one", async () => {
    const recorder = recordingSend();
    const section = (hosts: HostView[]) => (
      <StrictMode>
        <Hosts role="desktop" hosts={hosts} candidates={[]} send={recorder.send} onNotice={() => {}} />
      </StrictMode>
    );
    const view = render(section([LOCAL, DISTRO]));
    openAll();
    await userEvent.click(within(rowOf("This PC")).getByRole("button", { name: "Rescan This PC" }));
    const root = within(rowOf("globex")).getByRole("textbox", { name: "Clone folder 1 of globex" });
    await userEvent.clear(root);
    await userEvent.type(root, "/home/reviewer-a/code");
    // The click blurs the field: the root edit, then the move, both sent before any commit.
    await userEvent.click(within(rowOf("globex")).getByRole("button", { name: "Move globex up" }));
    await waitFor(() => expect(hostsSets(recorder.sent)).toHaveLength(2));

    // The root edit's commit comes; the move's has not.
    view.rerender(section([LOCAL, { ...DISTRO, settings: { ...DISTRO.settings, cloneRoots: ["/home/reviewer-a/code"] } }]));
    const claude = within(rowOf("This PC")).getByRole("textbox", { name: "claude path of This PC" });
    await userEvent.clear(claude);
    await userEvent.tab();

    await waitFor(() => expect(hostsSets(recorder.sent)).toHaveLength(3));
    const last = hostsSets(recorder.sent)[2];
    expect(last?.map((host) => host.name)).toEqual(["globex", "This PC"]);
    expect([last?.[0]?.settings.cloneRoots, last?.[1]?.settings.claudePath]).toEqual([["/home/reviewer-a/code"], null]);
  });

  test("an edit after a refused one builds on the snapshot, not on the refused list", async () => {
    // Each reply waits until the test gives it, so the edits are in flight together.
    const sent: Request[] = [];
    const replies: ((reply: Reply) => void)[] = [];
    const send = (request: Request) => {
      sent.push(request);
      return new Promise<Reply>((resolve) => replies.push(resolve));
    };
    render(
      <StrictMode>
        <Hosts role="desktop" hosts={[LOCAL, DISTRO]} candidates={[]} send={send} onNotice={() => {}} />
      </StrictMode>,
    );
    openAll();
    const root = within(rowOf("globex")).getByRole("textbox", { name: "Clone folder 1 of globex" });
    await userEvent.clear(root);
    await userEvent.type(root, "/home/reviewer-a/refused{Enter}");
    await userEvent.click(within(rowOf("globex")).getByRole("button", { name: "Move globex up" }));
    await waitFor(() => expect(hostsSets(sent)).toHaveLength(2));

    // The root edit is refused while the move built on it is still in flight.
    replies[0]?.({ req: sent[0]?.req ?? null, ok: false, rev: 1, error: { code: "invalid", message: "globex: the clone folder is refused" } });
    await waitFor(() => expect(reasons()).toEqual(["globex: the clone folder is refused"]));
    const claude = within(rowOf("This PC")).getByRole("textbox", { name: "claude path of This PC" });
    await userEvent.clear(claude);
    await userEvent.tab();

    await waitFor(() => expect(hostsSets(sent)).toHaveLength(3));
    expect(hostsSets(sent)[2]?.[1]?.settings.cloneRoots).toEqual(["/home/reviewer-a/src"]);
  });

  test("a move keeps the focus on the moved row's move button that still works", async () => {
    mountLive();
    await userEvent.click(within(rowOf("This PC")).getByRole("button", { name: "Move This PC down" }));

    // This PC is last now: its Down is disabled, so its Up takes the focus.
    await waitFor(() => expect([...document.querySelectorAll("[data-host]")].map((row) => row.getAttribute("data-host"))).toEqual(["globex", "This PC"]));
    await waitFor(() => expect(document.activeElement).toBe(within(rowOf("This PC")).getByRole("button", { name: "Move This PC up" })));
  });

  test("removing a clone folder gives the focus to the host's new folder field", async () => {
    const { sent } = mountLive();
    await userEvent.click(within(rowOf("This PC")).getByRole("button", { name: "Remove the clone folder /home/reviewer-a/gone of This PC" }));

    await waitFor(() => expect(hostsSets(sent).at(-1)?.[0]?.settings.cloneRoots).toEqual(["/home/reviewer-a/Repositories"]));
    await waitFor(() => expect(rowOf("This PC").querySelectorAll("[data-part=clone-root]")).toHaveLength(1));
    expect(document.activeElement).toBe(within(rowOf("This PC")).getByRole("textbox", { name: "New clone folder for This PC" }));
  });

  test("its actions sit under the words that say they act at once, Add SSH machine the primary one", () => {
    mount();
    const actions = screen.getByRole("group", { name: "Actions · act at once, not staged" });
    expect([...actions.querySelectorAll<HTMLElement>("button")].map((button) => button.dataset["action"])).toEqual(["rescan-all", "open-add-ssh"]);
    expect(screen.queryByText("Host changes apply at once; Cancel does not undo them.")).toBeNull();
  });

  test("a missing root shows not found", () => {
    mount();
    const roots = [...rowOf("This PC").querySelectorAll<HTMLElement>("[data-part=clone-root]")];
    expect(roots.map((root) => within(root).queryByText("not found") !== null)).toEqual([false, true]);
    // The distro never scanned: its root has no mark.
    expect(within(rowOf("globex")).queryByText("not found")).toBeNull();
  });

  test("a refusal lists the engines reasons, and says them in the HUD's notice too", async () => {
    const { notices } = mount([LOCAL, DISTRO], [], (request) => ({
      req: request.req,
      ok: false,
      rev: 1,
      error: { code: "invalid", message: "two hosts are named globex\nglobex: the WSL distro starts with -: -x" },
    }));
    await userEvent.click(within(rowOf("globex")).getByRole("button", { name: "Move globex up" }));

    await waitFor(() => expect(reasons()).toEqual(["two hosts are named globex", "globex: the WSL distro starts with -: -x"]));
    expect(screen.getByRole("alert").dataset["part"]).toBe("host-reasons");
    expect(notices).toEqual(["Hosts not sent: two hosts are named globex; globex: the WSL distro starts with -: -x"]);
  });

  test("move up and down reorder the whole list, and stop at either end", async () => {
    const { sent } = mount();
    expect(within(rowOf("This PC")).getByRole<HTMLButtonElement>("button", { name: "Move This PC up" }).disabled).toBe(true);
    expect(within(rowOf("globex")).getByRole<HTMLButtonElement>("button", { name: "Move globex down" }).disabled).toBe(true);
    await userEvent.click(within(rowOf("This PC")).getByRole("button", { name: "Move This PC down" }));
    await waitFor(() => expect(hostsSets(sent).map((list) => list.map((host) => host.name))).toEqual([["globex", "This PC"]]));
  });

  test("an untick asks first, then sends the list without the machine", async () => {
    const { sent } = mount();
    const tick = () => within(document.querySelector<HTMLElement>('[data-machine="globex"]')!).getByRole("checkbox", { name: "Agents may run on globex" });
    await userEvent.click(tick());
    const asked = screen.getByRole("dialog", { name: "Remove the machine globex?" });
    await userEvent.click(within(asked).getByRole("button", { name: "Cancel" }));
    expect(sent).toEqual([]);

    await userEvent.click(tick());
    await userEvent.click(within(screen.getByRole("dialog", { name: "Remove the machine globex?" })).getByRole("button", { name: "Remove" }));
    await waitFor(() => expect(hostsSets(sent)).toEqual([[{ name: "This PC", kind: LOCAL.kind, settings: LOCAL.settings }]]));
  });

  test("rescan sends host.rescan", async () => {
    const { sent } = mount();
    await userEvent.click(within(rowOf("globex")).getByRole("button", { name: "Rescan globex" }));
    await waitFor(() => expect(sent.map((request) => request.type === "host.rescan" && request.name)).toEqual(["globex"]));
  });

  test("a Rescan on its way says so on its button, and a second press sends nothing more", async () => {
    const sent: Request[] = [];
    const replies: (() => void)[] = [];
    const send = (request: Request) => {
      sent.push(request);
      return new Promise<Reply>((resolve) => replies.push(() => resolve({ req: request.req, ok: true, rev: 2 })));
    };
    render(<Hosts role="desktop" hosts={[LOCAL, DISTRO]} candidates={[]} send={send} onNotice={() => {}} />);
    openAll();
    const rescan = within(rowOf("globex")).getByRole("button", { name: "Rescan globex" });
    await userEvent.click(rescan);
    await waitFor(() => expect([rescan.textContent, rescan.getAttribute("aria-disabled")]).toEqual(["Rescanning…", "true"]));
    // It keeps the focus (`aria-disabled`, not `disabled`): a removed row's focus may come back to it.
    await userEvent.click(rescan, { force: true });
    expect(sent.map((request) => request.type)).toEqual(["host.rescan"]);
    act(() => replies.forEach((reply) => reply()));
    await waitFor(() => expect([rescan.textContent, rescan.getAttribute("aria-disabled")]).toEqual(["Rescan", null]));
  });

  test("Add WSL distro offers the distros no host runs in, and adds one last", async () => {
    const { sent } = mount([LOCAL, DISTRO], [
      { distro: "globex", hasClaude: true },
      { distro: "acme", hasClaude: false },
    ]);
    expect(screen.queryByRole("button", { name: "Add WSL distro globex" })).toBeNull();
    await userEvent.click(screen.getByRole("button", { name: "Add WSL distro acme (no Claude Code)" }));
    await waitFor(() => expect(hostsSets(sent)).toHaveLength(1));
    expect(hostsSets(sent)[0]?.at(-1)).toEqual({
      name: "acme",
      kind: { type: "wsl", distro: "acme" },
      settings: { claudePath: null, ghPath: null, cloneRoots: [], qaAddress: null, agentsAtOnce: 2, agents: true, buildsAtOnce: null, callsAtOnce: 4 },
    });
  });

  test("offers no Add WSL distro without candidates", () => {
    mount();
    expect(screen.queryByText("Add WSL distro")).toBeNull();
  });
});

describe("no clone folders", () => {
  test("says the scan looks in the usual folders of the host's home, until one is set", () => {
    mount([LOCAL, { ...DISTRO, settings: { ...DISTRO.settings, cloneRoots: [] } }]);
    const note = "With no clone folder set, the scan looks in the usual folders of this machine's home.";
    expect(within(rowOf("globex")).getByText(note)).toBeTruthy();
    expect(within(rowOf("This PC")).queryByText(note)).toBeNull();
  });
});

describe("the QA address", () => {
  const field = (name: string) => within(rowOf(name)).getByRole<HTMLInputElement>("textbox", { name: `QA address of ${name}` });

  test("sits on each host, with the note beside it", () => {
    mount();
    for (const name of ["This PC", "globex"]) {
      expect(field(name).value).toBe("");
      expect(within(rowOf(name)).getByText("The dev server must listen beyond localhost, such as with --host.")).toBeTruthy();
    }
  });

  test("shows the saved address", () => {
    mount([LOCAL, { ...DISTRO, settings: { ...DISTRO.settings, qaAddress: "globex.ts.net", agentsAtOnce: 2, agents: true, buildsAtOnce: null, callsAtOnce: 4 } }]);
    expect(field("globex").value).toBe("globex.ts.net");
  });

  test("Enter sends the address with the whole list; blank sends none", async () => {
    const { sent } = mountLive();
    await userEvent.type(field("globex"), "globex.ts.net{Enter}");
    await waitFor(() => expect(hostsSets(sent)).toHaveLength(1));
    expect(hostsSets(sent)[0]?.map((config) => config.settings.qaAddress)).toEqual([null, "globex.ts.net"]);

    await userEvent.clear(field("globex"));
    await userEvent.keyboard("{Enter}");
    await waitFor(() => expect(hostsSets(sent)).toHaveLength(2));
    expect(hostsSets(sent)[1]?.map((config) => config.settings.qaAddress)).toEqual([null, null]);
  });

  test("a refused address shows the engine's reason", async () => {
    mount([LOCAL, DISTRO], [], (request) =>
      request.type === "hosts.set"
        ? { req: request.req, ok: false, rev: 1, error: { code: "invalid", message: "globex: the QA address is not one word: a b" } }
        : { req: request.req, ok: true, rev: 1 },
    );
    await userEvent.type(field("globex"), "a b{Enter}");
    await waitFor(() => expect(reasons()).toEqual(["globex: the QA address is not one word: a b"]));
  });
});

describe("a refused field", () => {
  const field = () => within(rowOf("globex")).getByRole<HTMLInputElement>("textbox", { name: "QA address of globex" });
  const notSaved = () => within(rowOf("globex")).queryByText("Not saved.");

  /** A section whose engine refuses each list with an address that is not `acme-box.ts.net`, or none. */
  function mountRefusing() {
    return mount([LOCAL, DISTRO], [], (request) => {
      const address = request.type === "hosts.set" ? request.hosts.find((host) => host.name === "globex")?.settings.qaAddress : null;
      return address === "a b"
        ? { req: request.req, ok: false, rev: 1, error: { code: "invalid", message: "globex: the QA address is not a host name: a b" } }
        : { req: request.req, ok: true, rev: 2 };
    });
  }

  test("says it is not saved, and Enter sends the same text again", async () => {
    const { sent } = mountRefusing();
    await userEvent.type(field(), "a b{Enter}");
    await waitFor(() => expect(notSaved()).toBeTruthy());
    expect(field().getAttribute("aria-invalid")).toBe("true");
    expect(hostsSets(sent)).toHaveLength(1);

    await userEvent.keyboard("{Enter}");
    await waitFor(() => expect(hostsSets(sent)).toHaveLength(2));
    await waitFor(() => expect(notSaved()).toBeTruthy());
  });

  test("losing the focus does not send the refused text again", async () => {
    const { sent } = mountRefusing();
    await userEvent.type(field(), "a b{Enter}");
    await waitFor(() => expect(notSaved()).toBeTruthy());
    await userEvent.tab();
    expect(hostsSets(sent)).toHaveLength(1);
    expect(notSaved()).toBeTruthy();
  });

  test("still says so after another edit's success clears the section's reasons", async () => {
    mountRefusing();
    await userEvent.type(field(), "a b{Enter}");
    await waitFor(() => expect(reasons()).toHaveLength(1));
    await userEvent.type(within(rowOf("This PC")).getByRole("textbox", { name: "gh path of This PC" }), "/opt/acme/gh{Enter}");
    await waitFor(() => expect(reasons()).toEqual([]));
    expect(field().value).toBe("a b");
    expect(notSaved()).toBeTruthy();
  });

  test("clears once the engine takes a new text", async () => {
    const { sent } = mountRefusing();
    await userEvent.type(field(), "a b{Enter}");
    await waitFor(() => expect(notSaved()).toBeTruthy());
    await userEvent.clear(field());
    await userEvent.type(field(), "globex.ts.net{Enter}");
    await waitFor(() => expect(notSaved()).toBeNull());
    expect(hostsSets(sent).at(-1)?.at(-1)?.settings.qaAddress).toBe("globex.ts.net");
    expect(field().getAttribute("aria-invalid")).toBeNull();
  });

  test("clears when the text is the saved one again, with nothing sent", async () => {
    const { sent } = mountRefusing();
    await userEvent.type(field(), "a b{Enter}");
    await waitFor(() => expect(notSaved()).toBeTruthy());
    await userEvent.clear(field());
    await userEvent.keyboard("{Enter}");
    await waitFor(() => expect(notSaved()).toBeNull());
    expect(hostsSets(sent)).toHaveLength(1);
  });
});

describe("Add SSH machine", () => {
  const PASSED: HostTestResult = {
    steps: [
      { step: "reach", ok: true, warn: false, detail: "ssh connected" },
      { step: "platform", ok: true, warn: false, detail: "Linux x86_64" },
      { step: "helper", ok: true, warn: false, detail: "jarvis-engine uploaded; it answers" },
      { step: "clock", ok: true, warn: false, detail: "within 45 s of this machine's" },
      { step: "claude", ok: true, warn: false, detail: "2.1.318 (Claude Code)" },
      { step: "gh", ok: false, warn: true, detail: "not found on the host's PATH" },
      { step: "logins", ok: false, warn: true, detail: "gh is not logged in" },
      { step: "clones", ok: false, warn: true, detail: "no clones found" },
    ],
    passed: true,
  };
  const REFUSED_REACH: HostTestResult = {
    steps: [{ step: "reach", ok: false, warn: false, detail: "ssh: connect to host down port 22: Connection refused" }],
    passed: false,
  };

  /** The step's panel, opened by Add SSH machine first when it is shut. */
  const pane = () => {
    if (document.querySelector("[data-part=add-ssh]") === null) {
      fireEvent.click(document.querySelector<HTMLElement>("[data-action=open-add-ssh]")!);
    }
    return document.querySelector<HTMLElement>("[data-part=add-ssh]")!;
  };
  const alias = () => within(pane()).getByRole<HTMLInputElement>("textbox", { name: "SSH alias" });
  const testButton = () => within(pane()).getByRole<HTMLButtonElement>("button", { name: /^Test/ });
  const addButton = () => within(pane()).getByRole<HTMLButtonElement>("button", { name: /^Add\b/ });
  const stepLines = () => [...pane().querySelectorAll<HTMLElement>("[data-part=test-step]")].map((step) => [...step.children].map((part) => part.textContent).join(" · "));
  const hostTests = (sent: readonly Request[]) => sent.flatMap((request) => (request.type === "host.test" ? [request] : []));

  /** The section whose `host.test`s wait, each answered by hand. */
  function mountHeld() {
    const sent: Request[] = [];
    const answers = new Map<string, (reply: Reply) => void>();
    const send = (request: Request) => {
      sent.push(request);
      if (request.type === "host.test") {
        const { kind } = request;
        return new Promise<Reply>((resolve) => answers.set(kind.type === "ssh" ? kind.alias : "", resolve));
      }
      return Promise.resolve<Reply>({ req: request.req, ok: true, rev: 2 });
    };
    render(
      <StrictMode>
        <Hosts role="desktop" hosts={[LOCAL, DISTRO]} candidates={[]} send={send} onNotice={() => {}} />
      </StrictMode>,
    );
    openAll();
    const answer = (name: string, result: HostTestResult) => {
      answers.get(name)?.({ req: name, ok: true, rev: 2, result });
    };
    return { sent, answer };
  }

  test("starts empty, with Test and Add off", () => {
    mount();
    expect(alias().value).toBe("");
    expect(testButton().disabled).toBe(true);
    expect(addButton().disabled).toBe(true);
  });

  test("Test sends the alias, trimmed, as an ssh host with no settings", async () => {
    const { sent, answer } = mountHeld();
    await userEvent.type(alias(), " acme-box ");
    await userEvent.click(testButton());
    expect(hostTests(sent)).toEqual([
      expect.objectContaining({ kind: { type: "ssh", alias: "acme-box" }, settings: { claudePath: null, ghPath: null, cloneRoots: [], qaAddress: null, agentsAtOnce: 2, agents: true, buildsAtOnce: null, callsAtOnce: 4 } }),
    ]);
    answer("acme-box", PASSED);
  });

  test("Enter in the field tests, and does not submit Settings' form", async () => {
    const { sent, answer } = mountHeld();
    await userEvent.type(alias(), "acme-box{Enter}");
    expect(hostTests(sent)).toHaveLength(1);
    answer("acme-box", PASSED);
  });

  test("each step shows, and warnings pass: Add opens", async () => {
    const { answer } = mountHeld();
    await userEvent.type(alias(), "acme-box");
    await userEvent.click(testButton());
    expect(addButton().disabled).toBe(true);
    await act(async () => answer("acme-box", PASSED));
    // Parity M2: the board's name, then its word, then the detail, close together.
    expect(stepLines()).toEqual([
      "reach · ok · ssh connected",
      "system · ok · Linux x86_64",
      "helper · ok · jarvis-engine uploaded; it answers",
      "clock · ok · within 45 s of this machine's",
      "agent tool · ok · 2.1.318 (Claude Code)",
      "code host · warning · not found on the host's PATH",
      "sign-ins · warning · gh is not logged in",
      "clones · warning · no clones found",
    ]);
    const step = pane().querySelector<HTMLElement>("[data-part=test-step][data-step=gh]")!;
    expect([getComputedStyle(step.children[0]!).textTransform, getComputedStyle(step).justifyContent]).toEqual(["uppercase", "normal"]);
    expect(pane().querySelector("[data-part=test-verdict]")?.textContent).toMatch(/^Passed/);
    expect(pane().querySelector("[data-part=test-verdict-next]")?.textContent).toBe("Jarvis clones a repository when you tie it to this machine.");
    expect(addButton().disabled).toBe(false);
  });

  test("a test that did not pass shows why, and Add stays off", async () => {
    const { answer } = mountHeld();
    await userEvent.type(alias(), "down");
    await userEvent.click(testButton());
    await act(async () => answer("down", REFUSED_REACH));
    expect(stepLines()).toEqual(["reach · failed · ssh: connect to host down port 22: Connection refused"]);
    expect(pane().querySelector("[data-part=test-verdict]")?.textContent).toBe("The test of down did not pass.");
    expect(addButton().disabled).toBe(true);
  });

  test("an edit closes Add and clears the steps, even back to the tested alias", async () => {
    const { answer } = mountHeld();
    await userEvent.type(alias(), "acme-box");
    await userEvent.click(testButton());
    await act(async () => answer("acme-box", PASSED));
    expect(addButton().disabled).toBe(false);

    await userEvent.type(alias(), "2");
    expect(addButton().disabled).toBe(true);
    expect(stepLines()).toEqual([]);

    await userEvent.type(alias(), "{Backspace}");
    expect(alias().value).toBe("acme-box");
    expect(addButton().disabled).toBe(true);
  });

  test("Test stays pressed while it runs, and says it works; the same alias is not sent twice", async () => {
    const { sent, answer } = mountHeld();
    await userEvent.type(alias(), "acme-box");
    await userEvent.click(testButton());
    expect(testButton().textContent).toBe("Testing…");
    expect(testButton().getAttribute("aria-pressed")).toBe("true");
    expect(testButton().getAttribute("aria-disabled")).toBe("true");
    expect(pane().querySelector("[data-part=test-working]")?.textContent).toContain("acme-box");

    // `aria-disabled` keeps the focus and the clicks, which the browser's own click refuses to try.
    fireEvent.click(testButton());
    expect(hostTests(sent)).toHaveLength(1);
    expect(document.activeElement).toBe(testButton());

    await act(async () => answer("acme-box", PASSED));
    expect(testButton().textContent).toBe("Test again");
    expect(testButton().getAttribute("aria-pressed")).toBeNull();
    expect(pane().querySelector("[data-part=test-working]")).toBeNull();
  });

  test("a second alias tests beside the first, whose late answer opens no Add", async () => {
    const { sent, answer } = mountHeld();
    await userEvent.type(alias(), "acme-box");
    await userEvent.click(testButton());
    await userEvent.clear(alias());
    await userEvent.type(alias(), "globex-box");
    expect(testButton().textContent).toBe("Test");
    await userEvent.click(testButton());
    expect(hostTests(sent)).toHaveLength(2);

    await act(async () => answer("acme-box", PASSED));
    expect(addButton().disabled).toBe(true);
    expect(stepLines()).toEqual([]);
    expect(testButton().textContent).toBe("Testing…");

    await act(async () => answer("globex-box", REFUSED_REACH));
    expect(stepLines()).toHaveLength(1);
    expect(addButton().disabled).toBe(true);
  });

  test("a refused test shows the engine's reason in the pane", async () => {
    mount([LOCAL, DISTRO], [], (request) => ({ req: request.req, ok: false, rev: 1, error: { code: "invalid", message: "the SSH alias holds whitespace: a b" } }));
    await userEvent.type(alias(), "a b");
    await userEvent.click(testButton());
    await waitFor(() => expect(pane().querySelector("[data-part=test-reasons]")?.textContent).toBe("the SSH alias holds whitespace: a b"));
    expect(addButton().disabled).toBe(true);
  });

  test("a send that fails shows why, and ends the working state", async () => {
    const send = () => Promise.reject(new Error("the engine restarted"));
    render(<Hosts role="desktop" hosts={[LOCAL]} candidates={[]} send={send} onNotice={() => {}} />);
    openAll();
    await userEvent.type(alias(), "acme-box");
    await userEvent.click(testButton());
    await waitFor(() => expect(pane().querySelector("[data-part=test-reasons]")?.textContent).toBe("the engine restarted"));
    expect(testButton().textContent).toBe("Test again");
  });

  test("Add sends the whole list with the host last, then the step shuts, empty, and Add SSH machine takes the focus", async () => {
    const { sent } = mountLive([LOCAL, DISTRO], PASSED);
    await userEvent.type(alias(), "acme-box");
    await userEvent.click(testButton());
    await waitFor(() => expect(addButton().disabled).toBe(false));
    await userEvent.click(addButton());

    await waitFor(() => expect(rowOf("acme-box")).toBeTruthy());
    expect(hostsSets(sent)).toHaveLength(1);
    expect(hostsSets(sent)[0]?.at(-1)).toEqual({
      name: "acme-box",
      kind: { type: "ssh", alias: "acme-box" },
      settings: { claudePath: null, ghPath: null, cloneRoots: [], qaAddress: null, agentsAtOnce: 2, agents: true, buildsAtOnce: null, callsAtOnce: 4 },
    });
    expect(hostsSets(sent)[0]?.map((config) => config.name)).toEqual(["This PC", "globex", "acme-box"]);
    await waitFor(() => expect(document.querySelector("[data-part=add-ssh]")).toBeNull());
    expect(document.activeElement).toBe(document.querySelector("[data-action=open-add-ssh]"));
    expect(alias().value).toBe("");
    expect(addButton().disabled).toBe(true);
    expect(stepLines()).toEqual([]);
  });

  /** The section at a passed test of `acme-box`, whose `hosts.set` waits to be answered by hand. */
  async function mountAdding() {
    const sent: Request[] = [];
    const answers: ((reply: Reply) => void)[] = [];
    const send = (request: Request) => {
      sent.push(request);
      return request.type === "hosts.set"
        ? new Promise<Reply>((resolve) => answers.push(resolve))
        : Promise.resolve<Reply>({ req: request.req, ok: true, rev: 2, result: PASSED });
    };
    render(
      <StrictMode>
        <Hosts role="desktop" hosts={[LOCAL, DISTRO]} candidates={[]} send={send} onNotice={() => {}} />
      </StrictMode>,
    );
    openAll();
    await userEvent.type(alias(), "acme-box");
    await userEvent.click(testButton());
    await waitFor(() => expect(addButton().disabled).toBe(false));
    return { sent, answer: (reply: Reply) => answers.at(-1)?.(reply) };
  }

  test("a second press of Add while the first is in flight sends nothing, and the field holds still", async () => {
    const { sent, answer } = await mountAdding();
    fireEvent.click(addButton());
    await waitFor(() => expect(addButton().getAttribute("aria-disabled")).toBe("true"));
    fireEvent.click(addButton());
    expect(hostsSets(sent)).toHaveLength(1);
    expect(alias().readOnly).toBe(true);
    fireEvent.change(alias(), { target: { value: "typed-meanwhile" } });
    expect(alias().value).toBe("acme-box");
    fireEvent.click(testButton());
    expect(hostTests(sent)).toHaveLength(1);

    await act(async () => answer({ req: "h", ok: true, rev: 2 }));
    expect(document.querySelector("[data-part=add-ssh]")).toBeNull();
    // The second press took nothing from the first: its focus move lands once the step shuts.
    await waitFor(() => expect(document.activeElement).toBe(document.querySelector("[data-action=open-add-ssh]")));
    expect(alias().value).toBe("");
    expect(alias().readOnly).toBe(false);
    expect(addButton().getAttribute("aria-disabled")).not.toBe("true");
  });

  test("a refusal in flight gives Add and the field back, with the alias", async () => {
    const { sent, answer } = await mountAdding();
    fireEvent.click(addButton());
    await waitFor(() => expect(addButton().getAttribute("aria-disabled")).toBe("true"));
    await act(async () => answer({ req: "h", ok: false, rev: 1, error: { code: "invalid", message: "two hosts are named acme-box" } }));
    expect(alias().value).toBe("acme-box");
    expect(alias().readOnly).toBe(false);
    expect(addButton().getAttribute("aria-disabled")).not.toBe("true");
    fireEvent.click(addButton());
    await waitFor(() => expect(hostsSets(sent)).toHaveLength(2));
    await act(async () => answer({ req: "h", ok: true, rev: 2 }));
  });

  test("an Add the engine refuses keeps the alias and shows its reason", async () => {
    mount([LOCAL, DISTRO], [], (request) =>
      request.type === "host.test"
        ? { req: request.req, ok: true, rev: 1, result: PASSED }
        : { req: request.req, ok: false, rev: 1, error: { code: "invalid", message: "two hosts are named globex" } },
    );
    await userEvent.type(alias(), "globex");
    await userEvent.click(testButton());
    await waitFor(() => expect(addButton().disabled).toBe(false));
    await userEvent.click(addButton());
    await waitFor(() => expect(reasons()).toEqual(["two hosts are named globex"]));
    expect(alias().value).toBe("globex");
    expect(addButton().disabled).toBe(false);
  });
});

describe("on a remote client", () => {
  const CANDIDATES: HostCandidate[] = [{ distro: "initech", hasClaude: true }];

  function mountRemote() {
    const recorder = recordingSend();
    render(
      <StrictMode>
        <Hosts role="remote" hosts={[LOCAL, DISTRO]} candidates={CANDIDATES} send={recorder.send} onNotice={() => {}} />
      </StrictMode>,
    );
    openAll();
    return recorder;
  }

  const section = () => document.querySelector<HTMLElement>("[data-part=hosts]")!;

  test("it is read-only: each host's settings as text, Re-check all, each card's toggle and Rescan its only controls, and the lock's line before anything else", () => {
    mountRemote();
    // Help's About (issue #6) reads, so a remote tab has it too.
    const controls = [...section().querySelectorAll<HTMLElement>("button:not([data-action=toggle-help]), input, textarea")].filter((control) => control.closest("dialog") === null && !(control as HTMLInputElement).disabled);
    // Board 3.13's switch first: the resource panel only reports, so a remote tab reads it too.
    expect(controls.map((control) => control.dataset["action"] ?? control.textContent)).toEqual(["Machine cards ✓", "Resources", "rescan-all", "toggle-host", "rescan-host", "toggle-host", "rescan-host"]);
    // Each machine's tick shows, and takes no press.
    expect([...section().querySelectorAll<HTMLInputElement>("[data-action=tick-machine]")].map((box) => box.disabled)).toEqual([true, true]);
    expect(section().querySelector("[data-action=open-add-ssh]")).toBeNull();
    expect([section().querySelector("[data-part=read-only-tag]")?.textContent, section().querySelector("[data-part=read-only]")?.textContent]).toEqual([READ_ONLY_TAG, readOnlyLine("hosts")]);
    // In the section's head, before anything else.
    expect(section().children[0]?.querySelector("[data-part=read-only]")).not.toBeNull();
    expect(within(section()).queryByText("Host changes apply at once; Cancel does not undo them.")).toBeNull();
    expect(section().querySelector("[data-part=add-ssh]")).toBeNull();
    expect(section().querySelector("[data-part=add-distro]")).toBeNull();
    const local = section().querySelector<HTMLElement>("[data-host='This PC']")!;
    expect(within(local).getByText("claude path").nextElementSibling?.textContent).toBe("/opt/acme/claude");
    expect(within(local).getByText("gh path").nextElementSibling?.textContent).toBe("the one on PATH");
    // The column's caption names the QA address once; its value alone under it (S7).
    expect(local.querySelector("[data-part=qa-address-value]")?.textContent).toBe("none: the link as the agent wrote it");
    // In the open details, once; the footer line's fact is the summary (board 3.9).
    const body = document.getElementById(within(local).getByRole("button", { name: "Details of This PC" }).getAttribute("aria-controls")!)!;
    expect(within(body).getAllByText(/^QA address$/i)).toHaveLength(1);
  });

  test("a clone folder shows whole, as text: a phone can neither hover nor scroll a field it may not edit", () => {
    mountRemote();
    const rows = [...section().querySelectorAll<HTMLElement>("[data-part=clone-root]")];
    expect(rows.map((row) => row.querySelector("[data-part=clone-root-path]")?.textContent).slice(0, 2)).toEqual(["/home/reviewer-a/Repositories", "/home/reviewer-a/gone"]);
    expect(rows.every((row) => row.querySelector("[data-part=clone-root-path]")?.textContent)).toBe(true);
    expect(rows.flatMap((row) => [...row.querySelectorAll("input, button")])).toEqual([]);
  });

  test("Rescan stays: the engine allows it from anywhere", async () => {
    const { sent } = mountRemote();
    const rescan = within(section()).getByRole("button", { name: "Rescan globex" });
    expect(rescan).toHaveProperty("disabled", false);
    expect(rescan.title).toBe("");
    await userEvent.click(rescan);
    await waitFor(() => expect(sent.map((request) => request.type)).toEqual(["host.rescan"]));
  });

  test("the desktop has no lock, and its fields and buttons", () => {
    mount([LOCAL, DISTRO], CANDIDATES);
    expect(document.querySelector("[data-part=read-only]")).toBeNull();
    expect(within(document.querySelector<HTMLElement>("[data-part=hosts]")!).getByRole("button", { name: "Move globex up" })).toHaveProperty("disabled", false);
    expect(document.querySelector("[data-part=hosts] [data-action=open-add-ssh]")).not.toBeNull();
  });

});

// Issue #60 (it replaced M5's copy of the path under its field): a clone folder shows once, in its field, which keeps
// inside its row on a phone; the field scrolls a long path, as any field does.
test("a long clone folder shows once, in its field, which keeps inside its row at every width", async () => {
  const folder = "/home/reviewer-a/Repositories/a-folder-with-a-long-name/and-more";
  mount([{ ...LOCAL, settings: { ...LOCAL.settings, cloneRoots: [folder] } }]);
  const row = document.querySelector<HTMLElement>("[data-part=clone-root]")!;
  const field = within(row).getByRole<HTMLInputElement>("textbox");
  expect(field.value).toBe(folder);
  expect(row.querySelector("[data-part=clone-root-path]")).toBeNull();
  for (const window of [PHONE_WINDOW, DESKTOP_WINDOW]) {
    await atWindow(window, () => {
      expect(field.getBoundingClientRect().right).toBeLessThanOrEqual(row.getBoundingClientRect().right);
    });
  }
});

const DOWN: HostView = {
  ...DISTRO,
  name: "acme-box",
  kind: { type: "ssh", alias: "acme-box" },
  state: { type: "unreachable", since: "2026-10-30T09:58:00Z", reason: "ssh: connect to host acme-box port 22: Connection timed out" },
};

/** The section with its cards as the snapshot leaves them (none opened by the test); `rerender` brings a new snapshot. */
function mountShut(hosts: HostView[], answer?: (request: Request) => Reply) {
  const recorder = recordingSend(answer);
  const notices: (string | null)[] = [];
  const section = (list: HostView[]) => (
    <StrictMode>
      <Hosts role="desktop" hosts={list} candidates={[]} send={recorder.send} onNotice={(text) => notices.push(text)} />
    </StrictMode>
  );
  const view = render(section(hosts));
  return { ...recorder, notices, rerender: (list: HostView[]) => view.rerender(section(list)) };
}

const toggleOf = (name: string) => within(rowOf(name)).getByRole("button", { name: `Details of ${name}` });
const isOpen = (name: string) => toggleOf(name).getAttribute("aria-expanded") === "true";
const partOf = (name: string, part: string) => rowOf(name).querySelector(`[data-part=${part}]`)?.textContent ?? null;

describe("a host's card", () => {
  test("its footer says its place (in order), state and clones; shut, it holds no field", () => {
    mountShut([LOCAL, DISTRO]);
    // The machine card names it (board 3.9); its details' head says its place.
    expect([...document.querySelectorAll<HTMLElement>("[data-machine]")].map((card) => card.dataset["machine"])).toEqual(["This PC", "globex"]);
    expect([...document.querySelectorAll<HTMLElement>("[data-host]")].map((card) => card.dataset["place"])).toEqual(["1", "2"]);
    expect([partOf("This PC", "host-state"), partOf("This PC", "clones-found")]).toEqual(["connected", "1 clone found"]);
    expect([partOf("globex", "host-state"), partOf("globex", "clones-found")]).toEqual(["connecting", null]);
    expect([isOpen("This PC"), isOpen("globex")]).toEqual([false, false]);
    expect(within(rowOf("This PC")).queryByRole("textbox")).toBeNull();
    // The footer line holds the machine's actions together, shut too (issue #60: Rescan, Up, Down and Test in one place).
    expect(within(rowOf("This PC")).getByRole("button", { name: "Test This PC" })).toBeTruthy();
    expect(within(rowOf("This PC")).getByRole("button", { name: "Rescan This PC" })).toBeTruthy();
  });

  test("its toggle opens its clone folders, tool paths and QA address, and shuts them again", async () => {
    mountShut([LOCAL, DISTRO]);
    await userEvent.click(toggleOf("This PC"));
    expect(isOpen("This PC")).toBe(true);
    const body = document.getElementById(toggleOf("This PC").getAttribute("aria-controls")!)!;
    expect([...body.querySelectorAll("p")].slice(0, 1).map((label) => label.textContent)).toEqual(["Clone folders"]);
    expect(within(body).getByText("Tool paths")).toBeTruthy();
    expect(within(body).getByRole("textbox", { name: "QA address of This PC" })).toBeTruthy();
    expect(within(body).getByRole("textbox", { name: "claude path of This PC" })).toBeTruthy();
    expect(within(body).getByRole("textbox", { name: "New clone folder for This PC" })).toBeTruthy();
    expect(isOpen("globex")).toBe(false);

    await userEvent.click(toggleOf("This PC"));
    expect(isOpen("This PC")).toBe(false);
    expect(within(rowOf("This PC")).queryByRole("textbox")).toBeNull();
  });

  test("the only host opens by itself, and stays open when a second one comes", () => {
    const { rerender } = mountShut([LOCAL]);
    expect(isOpen("This PC")).toBe(true);
    rerender([LOCAL, DISTRO]);
    expect([isOpen("This PC"), isOpen("globex")]).toEqual([true, false]);
  });

  test("a host that needs the user opens by itself, red, with its reason under the head; it stays open once it is back", () => {
    const { rerender } = mountShut([LOCAL, DOWN]);
    expect([isOpen("This PC"), isOpen("acme-box")]).toEqual([false, true]);
    expect(partOf("acme-box", "host-state")).toMatch(/^machine down since \d\d:\d\d$/);
    expect(partOf("acme-box", "host-reason")).toBe("ssh: connect to host acme-box port 22: Connection timed out");
    expect(getComputedStyle(rowOf("acme-box")).borderTopColor).not.toBe(getComputedStyle(rowOf("This PC")).borderTopColor);

    rerender([LOCAL, { ...DOWN, state: { type: "connecting" } }]);
    expect(isOpen("acme-box")).toBe(true);
    expect(partOf("acme-box", "host-reason")).toBeNull();
    expect(getComputedStyle(rowOf("acme-box")).borderTopColor).toBe(getComputedStyle(rowOf("This PC")).borderTopColor);
  });

  test("a host that turns unreachable later opens by itself; one whose helper is out of date too", () => {
    const { rerender } = mountShut([LOCAL, DISTRO, { ...DOWN, state: { type: "ok" } }]);
    expect([isOpen("globex"), isOpen("acme-box")]).toEqual([false, false]);
    rerender([LOCAL, { ...DISTRO, state: { type: "out-of-date", helper: "0.3.1" } }, DOWN]);
    expect([isOpen("This PC"), isOpen("globex"), isOpen("acme-box")]).toEqual([false, true, true]);
    expect([partOf("globex", "host-state"), partOf("globex", "host-reason")]).toEqual(["helper out of date", "the host's helper is version 0.3.1, not this engine's"]);
  });

  test("a card the user shut while its host was well opens again when the host next needs the user", async () => {
    const { rerender } = mountShut([LOCAL, DOWN]);
    rerender([LOCAL, { ...DOWN, state: { type: "ok" } }]);
    await userEvent.click(toggleOf("acme-box"));
    expect(isOpen("acme-box")).toBe(false);
    rerender([LOCAL, DOWN]);
    expect(isOpen("acme-box")).toBe(true);
  });

  test("a card the user shut stays shut while its host still needs the user", async () => {
    const { rerender } = mountShut([LOCAL, DOWN]);
    await userEvent.click(toggleOf("acme-box"));
    rerender([LOCAL, { ...DOWN, state: { ...DOWN.state, reason: "ssh: connect to host acme-box port 22: Connection refused" } as HostView["state"] }]);
    expect(isOpen("acme-box")).toBe(false);
  });

  test("the fold, named Details, holds the settings to edit; Rescan, Up and Down stay with Test on the footer line at every width; no Remove (issue #60, P5-R27)", async () => {
    mountShut([LOCAL, DISTRO]);
    const up = () => within(rowOf("globex")).queryByRole("button", { name: "Move globex up" });
    for (const window of [DESKTOP_WINDOW, PHONE_WINDOW]) {
      await atWindow(window, async () => {
        expect(isOpen("globex")).toBe(false);
        expect(up()).not.toBeNull();
        expect(within(rowOf("globex")).queryByRole("textbox")).toBeNull();
        expect(toggleOf("globex").textContent).toContain("Details");
        await userEvent.click(toggleOf("globex"));
        expect(within(rowOf("globex")).getAllByRole("textbox").length).toBeGreaterThan(0);
        expect(within(rowOf("globex")).getAllByRole("button", { name: "Rescan globex" })).toHaveLength(1);
        expect(rowOf("globex").querySelector("[data-action=remove-host]")).toBeNull();
        await userEvent.click(toggleOf("globex"));
      });
    }
  });

});

describe("Re-check all", () => {
  test("sends host.rescan for each host, in order, each card saying so until its own answer", async () => {
    const sent: Request[] = [];
    const replies: (() => void)[] = [];
    const send = (request: Request) => {
      sent.push(request);
      return new Promise<Reply>((resolve) => replies.push(() => resolve({ req: request.req, ok: true, rev: 2 })));
    };
    render(<Hosts role="desktop" hosts={[LOCAL, DISTRO]} candidates={[]} send={send} onNotice={() => {}} />);
    openAll();
    await userEvent.click(screen.getByRole("button", { name: "Re-check all" }));
    await waitFor(() => expect(within(rowOf("globex")).getByRole("button", { name: "Rescan globex" }).textContent).toBe("Rescanning…"));
    expect(within(rowOf("This PC")).getByRole("button", { name: "Rescan This PC" }).textContent).toBe("Rescanning…");
    expect(sent.map((request) => request.type === "host.rescan" && request.name)).toEqual(["This PC"]);

    await act(async () => replies[0]?.());
    await waitFor(() => expect(sent.map((request) => request.type === "host.rescan" && request.name)).toEqual(["This PC", "globex"]));
    expect(within(rowOf("This PC")).getByRole("button", { name: "Rescan This PC" }).textContent).toBe("Rescan");
    await act(async () => replies[1]?.());
    await waitFor(() => expect(within(rowOf("globex")).getByRole("button", { name: "Rescan globex" }).textContent).toBe("Rescan"));
  });

  test("Re-check all says so until the last host's answer, and a second press meanwhile sends nothing", async () => {
    const sent: Request[] = [];
    const replies: (() => void)[] = [];
    const send = (request: Request) => {
      sent.push(request);
      return new Promise<Reply>((resolve) => replies.push(() => resolve({ req: request.req, ok: true, rev: 2 })));
    };
    render(<Hosts role="desktop" hosts={[LOCAL, DISTRO, { ...DOWN, state: { type: "ok" } }]} candidates={[]} send={send} onNotice={() => {}} />);
    const all = document.querySelector<HTMLButtonElement>("[data-action=rescan-all]")!;
    await userEvent.click(all);
    await waitFor(() => expect(all.textContent).toBe("Re-checking…"));
    await act(async () => replies[0]?.());
    await waitFor(() => expect(sent).toHaveLength(2));
    expect(all.textContent).toBe("Re-checking…");
    await userEvent.click(all, { force: true });
    expect(sent.map((request) => request.type === "host.rescan" && request.name)).toEqual(["This PC", "globex"]);
    await act(async () => replies[1]?.());
    await waitFor(() => expect(sent).toHaveLength(3));
    expect(all.textContent).toBe("Re-checking…");
    await act(async () => replies[2]?.());
    await waitFor(() => expect(all.textContent).toBe("Re-check all"));
    expect(sent.map((request) => request.type === "host.rescan" && request.name)).toEqual(["This PC", "globex", "acme-box"]);
  });

  test("a refused Rescan stays when the next host's goes through, led by its host, in the HUD's notice too", async () => {
    const { notices } = mountShut([LOCAL, DISTRO], (request) =>
      request.type === "host.rescan" && request.name === "This PC"
        ? { req: request.req, ok: false, rev: 1, error: { code: "not_found", message: "no host This PC" } }
        : { req: request.req, ok: true, rev: 2 },
    );
    await userEvent.click(screen.getByRole("button", { name: "Re-check all" }));
    await waitFor(() => expect(reasons()).toEqual(["This PC: no host This PC"]));
    expect(notices).toEqual(["Rescan not sent: This PC: no host This PC"]);
  });

  test("stays on a remote client, whose Rescan the engine allows from anywhere", async () => {
    const recorder = recordingSend();
    render(<Hosts role="remote" hosts={[LOCAL, DISTRO]} candidates={[]} send={recorder.send} onNotice={() => {}} />);
    await userEvent.click(screen.getByRole("button", { name: "Re-check all" }));
    await waitFor(() => expect(recorder.sent.map((request) => request.type === "host.rescan" && request.name)).toEqual(["This PC", "globex"]));
  });
});

describe("the Add SSH machine step", () => {
  const openStep = () => userEvent.click(screen.getByRole("button", { name: "Add SSH machine" }));
  const step = () => document.querySelector<HTMLElement>("[data-part=add-ssh]");

  test("on a desktop it takes the actions' place above the cards, named where it is, its field focused; Cancel drops it", async () => {
    await atWindow(DESKTOP_WINDOW, async () => {
      mountShut([LOCAL, DISTRO]);
      await openStep();
      // The step's own head (S-e): its heading and its lead.
      expect(screen.getByRole("heading", { name: "Machines › Add SSH machine" })).toBeTruthy();
      expect(document.querySelector("[data-part=hosts] [data-part=lead]")?.textContent).toBe("Type an alias of your ssh config. Add opens only for the alias whose test passed.");
      expect(screen.queryByRole("group", { name: "Actions · act at once, not staged" })).toBeNull();
      expect(step()!.compareDocumentPosition(rowOf("This PC")) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
      expect(document.activeElement).toBe(within(step()!).getByRole("textbox", { name: "SSH alias" }));
      await userEvent.type(within(step()!).getByRole("textbox", { name: "SSH alias" }), "acme-box");

      await userEvent.click(within(step()!).getByRole("button", { name: "Cancel" }));
      expect(step()).toBeNull();
      expect(document.activeElement).toBe(screen.getByRole("button", { name: "Add SSH machine" }));
      await openStep();
      expect(within(step()!).getByRole<HTMLInputElement>("textbox", { name: "SSH alias" }).value).toBe("");
    });
  });

  test("on the phone it is a screen of its own: no card, no crumb (Settings' head bar holds its Back)", async () => {
    await atWindow(PHONE_WINDOW, async () => {
      mountShut([LOCAL, DISTRO]);
      await openStep();
      expect(document.querySelector("[data-host]")).toBeNull();
      expect(document.querySelector("[data-action=back-to-hosts]")).toBeNull();
      expect(step()?.textContent).not.toContain("Machines › Add SSH machine");
    });
  });

  test("a typed alias and a test in flight outlive the section: shown again, the step has the answer", async () => {
    const answers: ((reply: Reply) => void)[] = [];
    const send = (request: Request) =>
      request.type === "host.test" ? new Promise<Reply>((resolve) => answers.push(resolve)) : Promise.resolve<Reply>({ req: request.req, ok: true, rev: 2 });
    function Page({ shown }: { shown: boolean }) {
      // App holds the step, Settings open: the section comes and goes as another section shows.
      const sshAdd = useSshAdd({ send, onNotice: () => {}, active: true });
      return shown ? <MachinesSection shell={null} role="desktop" hosts={[LOCAL, DISTRO]} candidates={[]} send={send} onNotice={() => {}} sshAdd={sshAdd} /> : null;
    }
    const view = render(<Page shown />);
    await openStep();
    await userEvent.type(within(step()!).getByRole("textbox", { name: "SSH alias" }), "acme-box");
    await userEvent.click(within(step()!).getByRole("button", { name: /^Test/ }));

    view.rerender(<Page shown={false} />);
    expect(step()).toBeNull();
    await act(async () => answers[0]?.({ req: "t", ok: true, rev: 2, result: { steps: [{ step: "reach", ok: true, warn: false, detail: "ssh connected" }], passed: true } }));
    view.rerender(<Page shown />);

    expect(within(step()!).getByRole<HTMLInputElement>("textbox", { name: "SSH alias" }).value).toBe("acme-box");
    expect(step()?.querySelector("[data-part=test-verdict]")?.textContent).toMatch(/^Passed/);
    expect(within(step()!).getByRole<HTMLButtonElement>("button", { name: /^Add\b/ }).disabled).toBe(false);
  });

  test("a remote client has no step, even one the HUD holds open", () => {
    function Remote() {
      const sshAdd = useSshAdd({ send: recordingSend().send, onNotice: () => {}, active: true });
      return <MachinesSection shell={null} role="remote" hosts={[LOCAL]} candidates={[]} send={recordingSend().send} onNotice={() => {}} sshAdd={{ ...sshAdd, open: true }} />;
    }
    render(<Remote />);
    expect(step()).toBeNull();
    expect(screen.queryByRole("button", { name: "Add SSH machine" })).toBeNull();
    expect(document.querySelector("[data-action=back-to-hosts]")).toBeNull();
  });
});

test("a host that needs the user is named under the lead, and its link opens its card and brings it to the top (S-a)", async () => {
  mountShut([LOCAL, DOWN]);
  const line = document.querySelector<HTMLElement>("[data-part=hosts-need-you]")!;
  // Parity N1: a machine that is down is down.
  expect(line.textContent).toContain("1 machine is down: acme-box");
  const card = () => document.querySelector<HTMLElement>("[data-host='acme-box'] [data-action=toggle-host]")!;
  await userEvent.click(card());
  expect(card().getAttribute("aria-expanded")).toBe("false");

  await userEvent.click(within(line).getByRole("button", { name: /acme-box/ }));

  expect(card().getAttribute("aria-expanded")).toBe("true");
  expect(document.activeElement).toBe(card());
});

test("a host's clone count is muted whatever its state, and never breaks inside itself (S-c)", () => {
  mountShut([LOCAL, DOWN]);
  const count = document.querySelector<HTMLElement>("[data-host='This PC'] [data-part=clones-found]")!.parentElement!;
  const state = document.querySelector<HTMLElement>("[data-host='This PC'] [data-part=host-state]")!;
  expect(getComputedStyle(count).color).toBe("rgb(143, 166, 186)");
  expect(getComputedStyle(count).color).not.toBe(getComputedStyle(state).color);
  expect(getComputedStyle(count).whiteSpace).toBe("nowrap");
});

// Issue #60: Settings › Machines was the most cluttered screen. Each value shows once, the machine's actions sit
// together, the summary line says what a glance needs, the PATH folds, and the cards use the width.
describe("a machine card with less clutter (issue #60)", () => {
  const machine = (name: string) => document.querySelector<HTMLElement>(`[data-machine="${name}"]`)!;
  const PATH = ["/home/reviewer-a/.local/bin", "/home/reviewer-a/.cargo/bin", "/usr/local/sbin", "/usr/local/bin", "/usr/sbin", "/usr/bin", "/sbin", "/bin"];

  test("shut, the summary line holds the state, the clone folder and the QA address; open, each value shows once, in its own field", async () => {
    // Two machines: the only one would open by itself.
    mountShut([LOCAL, DISTRO]);
    expect(partOf("This PC", "clone-folder-fact")).toBe("Clone folder~/Repositories");
    expect(partOf("This PC", "qa-address-fact")).toBe("QA addressnone");
    await userEvent.click(toggleOf("This PC"));
    // The fields say them now: no fact on the summary line, no folder echoed as text under its field.
    expect(rowOf("This PC").querySelector("[data-part=clone-folder-fact]")).toBeNull();
    expect(rowOf("This PC").querySelector("[data-part=qa-address-fact]")).toBeNull();
    expect(rowOf("This PC").querySelector("[data-part=clone-root-path]")).toBeNull();
    expect(within(rowOf("This PC")).getAllByRole<HTMLInputElement>("textbox").filter((field) => field.value === "/home/reviewer-a/Repositories")).toHaveLength(1);
    expect(within(rowOf("This PC")).getByText("connected")).toBeTruthy();
  });

  test("the machine's actions sit together in one group, shut or open: Rescan, Up, Down and Test", async () => {
    mountShut([LOCAL, DISTRO]);
    const actions = (name: string) => within(rowOf(name)).getByRole("group", { name: `Actions of ${name}` });
    const words = (name: string) => [...actions(name).querySelectorAll<HTMLElement>("button")].map((button) => button.getAttribute("aria-label"));
    expect(words("This PC")).toEqual(["Rescan This PC", "Move This PC up", "Move This PC down", "Test This PC"]);
    await userEvent.click(toggleOf("globex"));
    expect(words("globex")).toEqual(["Rescan globex", "Move globex up", "Move globex down", "Test globex"]);
    // No second row of buttons in the fold.
    expect(rowOf("globex").querySelectorAll("[data-action=rescan-host]")).toHaveLength(1);
  });

  test("agents at once is the card's own labelled control, not a part of the summary line", () => {
    mountShut([LOCAL, DISTRO]);
    const more = within(machine("This PC")).getByRole("button", { name: "More agents on This PC" });
    expect(rowOf("This PC").contains(more)).toBe(false);
    expect(within(machine("This PC")).getByText(/agents at once/i)).toBeTruthy();
  });

  test("the PATH folds: its count and the first three folders, a press shows them all and folds them again", async () => {
    mount([{ ...LOCAL, probe: { ...LOCAL.probe!, path: PATH, pathFrom: "shell" } }]);
    const folders = () => [...rowOf("This PC").querySelectorAll("[data-part=helper-path] dd > span")].map((line) => line.textContent);
    expect(folders()).toEqual(PATH.slice(0, 3));
    const fold = within(rowOf("This PC")).getByRole("button", { name: "Show all 8 PATH folders" });
    expect(fold.getAttribute("aria-expanded")).toBe("false");
    await userEvent.click(fold);
    expect(folders()).toEqual(PATH);
    await userEvent.click(within(rowOf("This PC")).getByRole("button", { name: "Show the first 3 PATH folders" }));
    expect(folders()).toEqual(PATH.slice(0, 3));
  });

  test("a short PATH shows whole, with no fold", () => {
    mount([{ ...LOCAL, probe: { ...LOCAL.probe!, path: PATH.slice(0, 3), pathFrom: "shell" } }]);
    expect(within(rowOf("This PC")).queryByRole("button", { name: /PATH folders/ })).toBeNull();
  });

  // The maintainer, 2026-12-02: "Preferably 1 card horizontally, max 2": one a line at 1440, two only on a wider window.
  test("the cards sit one a line at 1440 and on a phone", async () => {
    await atWindow(DESKTOP_WINDOW, () => {
      mountShut([LOCAL, DISTRO]);
      const [first, second] = ["This PC", "globex"].map((name) => machine(name).getBoundingClientRect());
      expect(second!.top).toBeGreaterThan(first!.bottom);
    });
    await atWindow(PHONE_WINDOW, () => {
      const [first, second] = ["This PC", "globex"].map((name) => machine(name).getBoundingClientRect());
      expect(second!.top).toBeGreaterThan(first!.bottom);
    });
  });
});
