import { render, screen, waitFor, within } from "@testing-library/react";
import { userEvent } from "vitest/browser";
import { afterEach, describe, expect, test } from "vitest";
import "../index.css";
import type { HostView } from "../protocol/generated/HostView";
import type { RepoView } from "../protocol/generated/RepoView";
import type { Request } from "../protocol/generated/Request";
import { LOCAL_HOST } from "../transport/localHost";
import { RepositoriesScreen } from "./RepositoriesScreen";
import type { Send } from "./send";
import { atWindow, DESKTOP_WINDOW, unmountAll } from "./test-support";

afterEach(unmountAll);

const host = (name: string, clones: { repo: string; path: string }[] = [], cloneRoots: string[] = []): HostView => ({
  ...LOCAL_HOST,
  name,
  kind: name === "This machine" ? { type: "local" } : { type: "ssh", alias: name },
  clones,
  settings: { ...LOCAL_HOST.settings, cloneRoots },
});
const UBUNTU = host("Ubuntu", [
  { repo: "acme/demo", path: "~/Repositories/demo" },
  { repo: "acme/api", path: "~/Repositories/api" },
]);
const BUILD_BOX = host("build-box", [{ repo: "acme/demo", path: "~/Repositories/demo" }]);

function connected(repo: string, fields: Partial<RepoView>): RepoView {
  return { repo, state: "reading", setup: null, storedAllowList: [], noTests: false, hosts: [], access: null, clones: [], ...fields } as unknown as RepoView;
}

/** A recording engine: each request kept, each answered ok (github.repos with `choices`). */
function engine(answer: (request: Request) => { ok: boolean; result?: unknown; message?: string } = () => ({ ok: true })) {
  const sent: Request[] = [];
  const send: Send = async (request) => {
    sent.push(request);
    const { ok, result, message } = answer(request);
    return { req: "req" in request ? request.req : null, ok, rev: 1, ...(result === undefined ? {} : { result }), ...(ok ? {} : { error: { code: "invalid", message: message ?? "no" } }) };
  };
  return { sent, send };
}

const docs = (sent: Request[]) => sent.flatMap((request) => (request.type === "inbox.add" ? [request.doc] : []));
const setupDocs = (sent: Request[]) => docs(sent).flatMap((doc) => (doc.kind === "repoSetup" ? [doc] : []));
const passed = (sent: Request[]) => docs(sent).filter((doc) => doc.kind === "command" && doc.type === "setupPassed").length;

function mount({ hosts = [UBUNTU, BUILD_BOX], repos = [] as RepoView[], clonesOn = "Ubuntu", answer }: { hosts?: HostView[]; repos?: RepoView[]; clonesOn?: string | null; answer?: Parameters<typeof engine>[0] } = {}) {
  const { sent, send } = engine(answer);
  const notices: (string | null)[] = [];
  const screenOf = (shown: RepoView[]) => <RepositoriesScreen hosts={hosts} repos={shown} clonesOn={clonesOn} send={send} now={() => Date.parse("2026-11-28T10:00:00Z")} onNotice={(text) => notices.push(text)} />;
  const { rerender } = render(screenOf(repos));
  return { sent, notices, rerender: (shown: RepoView[]) => rerender(screenOf(shown)) };
}

const row = (repo: string) => document.querySelector<HTMLElement>(`[data-repo="${repo}"]`)!;
const chip = (repo: string, machine: string) => row(repo).querySelector<HTMLInputElement>(`[data-machine="${machine}"] [data-action="tie-machine"]`)!;
/** Ticks `repo`'s row: its machine chips show only then (board 3.4, parity M3). */
const tickRow = (repo: string) => userEvent.click(within(row(repo)).getByRole("checkbox", { name: `Connect ${repo}` }));

describe("the Repositories screen (board 3.4)", () => {
  test("found_clones_list_each_machine_that_holds_them", async () => {
    mount();
    expect(screen.getByRole("heading", { level: 1, name: "Which repositories should Jarvis work in?" })).toBeTruthy();
    expect(row("acme/demo").textContent).toContain("~/Repositories/demo");
    // Unticked, the row is one line and "Not connected." (board 3.4, parity M3): no machine chips.
    expect(row("acme/demo").textContent).toContain("Not connected.");
    expect(chip("acme/demo", "Ubuntu")).toBeNull();
    await tickRow("acme/demo");
    // Both machines hold acme/demo: neither chip says it lacks the clone.
    for (const machine of ["Ubuntu", "build-box"]) {
      expect(chip("acme/demo", machine)).toBeTruthy();
      expect(row("acme/demo").querySelector(`[data-machine="${machine}"]`)?.textContent).not.toContain("no clone");
    }
    expect(row("acme/demo").textContent).not.toContain("Not connected.");
  });

  test("the_repositories_screen_ticks_nothing_by_itself", () => {
    mount();
    for (const box of screen.getAllByRole("checkbox")) {
      expect((box as HTMLInputElement).checked).toBe(false);
    }
  });

  test("a_tick_on_a_machine_without_the_clone_says_jarvis_clones_it", async () => {
    mount();
    await tickRow("acme/api");
    // Under All, Ubuntu's clone is the clone: build-box gets none (P5-R33).
    const buildBox = () => row("acme/api").querySelector<HTMLElement>('[data-machine="build-box"]')!;
    expect(buildBox().textContent).toContain("not on this machine");
    await userEvent.click(chip("acme/api", "build-box"));
    expect(chip("acme/api", "build-box").getAttribute("aria-checked")).toBe("true");
    // The folder is the snapshot's: no folder set here, so the first one the machine's scan reads (D11).
    expect(buildBox().textContent).toContain("no clone: Jarvis clones it into ~/Repositories");
  });

  test("several_machines_show_their_order", async () => {
    mount();
    await tickRow("acme/demo");
    await userEvent.click(chip("acme/demo", "build-box"));
    await userEvent.click(chip("acme/demo", "Ubuntu"));
    expect(row("acme/demo").textContent).toContain("order: build-box, Ubuntu");
  });

  test("an_unticked_found_clone_is_not_connected", async () => {
    const { sent } = mount();
    await tickRow("acme/demo");
    await userEvent.click(chip("acme/demo", "Ubuntu"));
    await userEvent.click(screen.getByRole("button", { name: "Continue" }));
    await waitFor(() => expect(passed(sent)).toBe(1));
    expect(setupDocs(sent).map((doc) => [doc.repo, doc.rows.machines])).toEqual([["acme/demo", { kind: "order", machines: ["Ubuntu"] }]]);
  });

  test("continue_with_no_tick_is_skip", async () => {
    const { sent } = mount();
    await userEvent.click(screen.getByRole("button", { name: "Continue" }));
    await waitFor(() => expect(passed(sent)).toBe(1));
    expect(setupDocs(sent)).toEqual([]);
  });

  test("skip_and_continue_send_setup_passed", async () => {
    const skipped = mount();
    await userEvent.click(within(row("acme/demo")).getByRole("checkbox", { name: "Connect acme/demo" }));
    await userEvent.click(screen.getByRole("button", { name: "Skip" }));
    await waitFor(() => expect(passed(skipped.sent)).toBe(1));
    // Skip connects nothing, even a ticked row.
    expect(setupDocs(skipped.sent)).toEqual([]);
    unmountAll();
    const continued = mount();
    await userEvent.click(within(row("acme/demo")).getByRole("checkbox", { name: "Connect acme/demo" }));
    await userEvent.click(screen.getByRole("button", { name: "Continue" }));
    await waitFor(() => expect(passed(continued.sent)).toBe(1));
    // A row ticked with no machine ticked keeps the default Tie (All): its doc sets no row, so the engine reads its Setup.
    expect(setupDocs(continued.sent).map((doc) => [doc.repo, doc.rows.machines ?? null])).toEqual([["acme/demo", null]]);
    // The connects go first: setupPassed is the last request.
    expect(docs(continued.sent).at(-1)?.kind).toBe("command");
  });

  test("a refused connect keeps the screen: no setupPassed, the engine's reason shown", async () => {
    const { sent } = mount({ answer: (request) => (request.type === "inbox.add" && request.doc.kind === "repoSetup" ? { ok: false, message: "not a repository" } : { ok: true }) });
    await userEvent.click(within(row("acme/demo")).getByRole("checkbox", { name: "Connect acme/demo" }));
    await userEvent.click(screen.getByRole("button", { name: "Continue" }));
    await screen.findByText("acme/demo not connected: not a repository");
    expect(passed(sent)).toBe(0);
  });

  test("paste_a_link_connects_its_repository", async () => {
    const { sent } = mount();
    const field = document.querySelector<HTMLInputElement>('[data-field="repo-link"]')!;
    await userEvent.type(field, "https://github.com/acme/new/issues/4");
    await userEvent.click(document.querySelector<HTMLElement>('[data-action="add-link"]')!);
    // The pasted repository is a row of its own, ticked: the user's act.
    expect(within(row("acme/new")).getByRole("checkbox", { name: "Connect acme/new" })).toHaveProperty("checked", true);
    expect(field.value).toBe("");
    await userEvent.click(chip("acme/new", "build-box"));
    await userEvent.click(screen.getByRole("button", { name: "Continue" }));
    await waitFor(() => expect(passed(sent)).toBe(1));
    expect(setupDocs(sent).map((doc) => [doc.repo, doc.rows.machines])).toEqual([["acme/new", { kind: "order", machines: ["build-box"] }]]);
  });

  test("a repository picked from GitHub is a ticked row of its own", async () => {
    mount({ answer: (request) => (request.type === "github.repos" ? { ok: true, result: [{ repo: "acme/web", push: true, private: false }] } : { ok: true }) });
    await userEvent.click(screen.getByRole("button", { name: "Pick from GitHub" }));
    const dialog = await screen.findByRole("dialog", { name: "Pick from GitHub" });
    await userEvent.click(await within(dialog).findByRole("checkbox"));
    await userEvent.click(within(dialog).getByRole("button", { name: "Add 1" }));
    await waitFor(() => expect(within(row("acme/web")).getByRole("checkbox", { name: "Connect acme/web" })).toHaveProperty("checked", true));
  });

  test("a repository connected meanwhile leaves the found list: one row, and no second doc (review I1)", async () => {
    const { sent, rerender } = mount({ answer: (request) => (request.type === "inbox.add" && request.doc.kind === "repoSetup" && request.doc.repo === "acme/api" ? { ok: false, message: "refused" } : { ok: true }) });
    await userEvent.type(document.querySelector<HTMLInputElement>('[data-field="repo-link"]')!, "acme/new");
    await userEvent.click(document.querySelector<HTMLElement>('[data-action="add-link"]')!);
    await userEvent.click(within(row("acme/api")).getByRole("checkbox", { name: "Connect acme/api" }));
    await userEvent.click(screen.getByRole("button", { name: "Continue" }));
    await screen.findByText("acme/api not connected: refused");
    // acme/new's doc went through: the snapshot shows it connected.
    rerender([connected("acme/new", { access: "write" })]);
    await waitFor(() => expect(document.querySelectorAll('[data-repo="acme/new"]')).toHaveLength(1));
    expect(document.querySelector('[data-part="found-repositories"] [data-repo="acme/new"]')).toBeNull();
    await userEvent.click(screen.getByRole("button", { name: "Continue" }));
    await waitFor(() => expect(setupDocs(sent).filter((doc) => doc.repo === "acme/api")).toHaveLength(2));
    expect(setupDocs(sent).filter((doc) => doc.repo === "acme/new")).toHaveLength(1);
  });

  test("a pasted link of a connected repository says so and adds nothing", async () => {
    mount({ repos: [connected("acme/site", { access: "write" })] });
    await userEvent.type(document.querySelector<HTMLInputElement>('[data-field="repo-link"]')!, "https://github.com/acme/site");
    await userEvent.click(document.querySelector<HTMLElement>('[data-action="add-link"]')!);
    expect(await screen.findByText("acme/site is connected already.")).toBeTruthy();
    expect(document.querySelectorAll('[data-repo="acme/site"]')).toHaveLength(1);
  });

  test("a connected repository shows a ✓ and its word, never a check box (review P1)", () => {
    mount({ repos: [connected("acme/site", { access: "write" })] });
    const shown = row("acme/site");
    expect(within(shown).queryAllByRole("checkbox")).toEqual([]);
    expect(shown.textContent).toContain("connected");
    expect(shown.querySelector('[data-mark="ok"]')).toBeTruthy();
  });

  test("the order sits at the end of the chips' line, its names in the accent (board 3.4, review P2)", async () => {
    mount();
    await tickRow("acme/demo");
    await userEvent.click(chip("acme/demo", "build-box"));
    await userEvent.click(chip("acme/demo", "Ubuntu"));
    const order = row("acme/demo").querySelector<HTMLElement>('[data-part="tie-order"]')!;
    expect(order.closest("ul")?.getAttribute("aria-label")).toBe("Machines for acme/demo");
    expect(getComputedStyle(within(order).getByText("build-box, Ubuntu")).color).toBe("rgb(79, 216, 255)");
  });

  test("a link that names no repository says so, and adds nothing", async () => {
    mount();
    await userEvent.type(document.querySelector<HTMLInputElement>('[data-field="repo-link"]')!, "https://github.com/orgs/acme/projects/3");
    await userEvent.click(document.querySelector<HTMLElement>('[data-action="add-link"]')!);
    expect(await screen.findByText("A board link names no repository. Paste a repository or issue link.")).toBeTruthy();
  });

  test("the_connect_row_says_agents_may_run_its_hooks", async () => {
    mount();
    // A row says it once it is ticked: the tick is the consent, Continue sends it (D12, P5-R14).
    expect(row("acme/demo").querySelector('[data-part="trust-line"]')).toBeNull();
    await userEvent.click(within(row("acme/demo")).getByRole("checkbox", { name: "Connect acme/demo" }));
    expect(row("acme/demo").querySelector('[data-part="trust-line"]')?.textContent).toBe("Agents may run this repository's own hooks and tools.");
    expect(row("acme/api").querySelector('[data-part="trust-line"]')).toBeNull();
  });

  test("the_clone_folder_shows_and_change_edits_the_machines_folder", async () => {
    const { sent } = mount({ hosts: [host("This machine", [], [])], clonesOn: "This machine" });
    // P5-R32: no line before a row asks for a clone.
    expect(document.querySelector('[data-part="clone-folder"]')).toBeNull();
    await userEvent.type(document.querySelector<HTMLInputElement>('[data-field="repo-link"]')!, "acme/new");
    await userEvent.click(document.querySelector<HTMLElement>('[data-action="add-link"]')!);
    const line = document.querySelector<HTMLElement>('[data-part="clone-folder"]')!;
    // The folder is the snapshot's: the machine's set one, else the first its scan reads (D11, review M2).
    // P5-R36: the folder in the home reads ~/…, in the board's cyan mono.
    expect(line.textContent).toContain("Not on a machine yet? Jarvis clones it into ~/Repositories.");
    const folder = line.querySelector<HTMLElement>("[data-part=clone-folder-path]")!;
    expect([folder.textContent, getComputedStyle(folder).color, getComputedStyle(folder).fontFamily.startsWith('"Share Tech Mono"')]).toEqual(["~/Repositories", "rgb(79, 216, 255)", true]);
    await userEvent.click(within(line).getByRole("button", { name: "Change" }));
    const field = within(line).getByRole("textbox", { name: "Clone folder on This machine" });
    await userEvent.clear(field);
    await userEvent.type(field, "~/src");
    await userEvent.click(within(line).getByRole("button", { name: "Save" }));
    await waitFor(() => expect(sent.some((request) => request.type === "hosts.set")).toBe(true));
    const set = sent.find((request): request is Extract<Request, { type: "hosts.set" }> => request.type === "hosts.set")!;
    // P5-R36: a typed ~/… is the machine's home folder's (the helper takes only a folder from the root).
    expect(set.hosts[0]?.settings.cloneRoots).toEqual(["/home/reviewer-a/src"]);
  });

  test("the_clone_line_names_the_machine_the_engine_will_use (P5-R32, P5-R33)", async () => {
    mount({ clonesOn: "Ubuntu" });
    await userEvent.type(document.querySelector<HTMLInputElement>('[data-field="repo-link"]')!, "acme/new");
    await userEvent.click(document.querySelector<HTMLElement>('[data-action="add-link"]')!);
    // No chip and no clone anywhere: one line, the engine's machine.
    const lines = () => [...document.querySelectorAll<HTMLElement>('[data-part="clone-folder"]')].map((line) => line.dataset["machine"]);
    expect(lines()).toEqual(["Ubuntu"]);
    expect(document.querySelector('[data-part="clone-folder"]')?.textContent).toContain("on Ubuntu.");
    // A chip on build-box: that machine clones, not the engine's All machine.
    await userEvent.click(chip("acme/new", "build-box"));
    expect(lines()).toEqual(["build-box"]);
  });

  test("Skip and Continue stand at the line's end, as the Machines screen's Re-check and Continue (board 3.4, parity N3)", async () => {
    await atWindow(DESKTOP_WINDOW, () => {
      mount();
      const actions = document.querySelector<HTMLElement>('[data-part="repositories-actions"]')!;
      const continued = within(actions).getByRole("button", { name: "Continue" });
      expect(Math.abs(continued.getBoundingClientRect().right - actions.getBoundingClientRect().right)).toBeLessThanOrEqual(1);
      expect(getComputedStyle(actions).borderTopWidth).toBe("0px");
    });
  });

  test("a_read_only_repository_says_so", () => {
    mount({ repos: [connected("acme/site", { access: "read", clones: [{ host: "Ubuntu", state: { kind: "found", path: "~/site" } }] })] });
    expect(row("acme/site").textContent).toContain("read only: Jarvis cannot open a PR here");
    expect(row("acme/site").textContent).toContain("connected");
  });

  test("a_failed_clone_shows_its_reason_and_try_again", async () => {
    const { sent } = mount({
      repos: [
        connected("acme/api", {
          access: "write",
          clones: [
            { host: "Ubuntu", state: { kind: "found", path: "~/api" } },
            { host: "build-box", state: { kind: "failed", reason: "no space left on device" } },
          ],
        }),
      ],
    });
    expect(row("acme/api").textContent).toContain("clone failed: no space left on device");
    // The other machine still works.
    expect(row("acme/api").textContent).toContain("cloned: ~/api");
    await userEvent.click(within(row("acme/api")).getByRole("button", { name: "Try again on build-box" }));
    await waitFor(() => expect(sent.filter((request) => request.type === "repo.clone").map((request) => (request.type === "repo.clone" ? [request.repo, request.host] : null))).toEqual([["acme/api", "build-box"]]));
  });
});
