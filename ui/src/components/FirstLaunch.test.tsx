import { screen, waitFor, within } from "@testing-library/react";
import { userEvent } from "vitest/browser";
import { afterEach, describe, expect, test } from "vitest";
import "../index.css";
import type { HostView } from "../protocol/generated/HostView";
import type { Request } from "../protocol/generated/Request";
import { LOCAL_HOST } from "../transport/localHost";
import { atWindow, mountApp, PHONE_WINDOW, seeded, unmountAll, type Mounted } from "./test-support";

afterEach(unmountAll);

const FRESH = seeded({ batch: null, setupPassed: null });
const UBUNTU = { distro: "Ubuntu-24.04", hasClaude: true };
const NO_CLAUDE: HostView = {
  ...LOCAL_HOST,
  probe: { ...LOCAL_HOST.probe!, claude: null },
};
const WSL_HOST: HostView = {
  ...LOCAL_HOST,
  name: "Ubuntu-24.04",
  kind: { type: "wsl", distro: "Ubuntu-24.04" },
};

async function machinesScreen(): Promise<HTMLElement> {
  await screen.findByRole("heading", {
    level: 1,
    name: "Where do agents run?",
  });
  return document.querySelector<HTMLElement>("[data-view=first-launch]")!;
}

/** The machine's card; throws while it is not there, so `waitFor` waits for it. */
function card(name: string): HTMLElement {
  const found = document.querySelector<HTMLElement>(`[data-machine="${name}"]`);
  if (found === null) {
    throw new Error(`no card of ${name}`);
  }
  return found;
}
/**
 * The nearest box above `element` the user can scroll (by the wheel, touch or the keyboard): its `overflow-y` is `auto`
 * or `scroll` (the page's own scroller: anything but `hidden` or `clip`) and its content is taller than it. A box that
 * clips scrolls only for a script, so it is none.
 */
function userScroller(element: Element): HTMLElement | null {
  for (let box = element.parentElement; box !== null; box = box.parentElement) {
    const { overflowY } = getComputedStyle(box);
    const scrolls = box === document.scrollingElement ? overflowY !== "hidden" && overflowY !== "clip" : overflowY === "auto" || overflowY === "scroll";
    if (scrolls && box.scrollHeight > box.clientHeight) {
      return box;
    }
  }
  return null;
}

const hostsSets = (app: Mounted) => app.transport.sent.filter((request): request is Extract<Request, { type: "hosts.set" }> => request.type === "hosts.set");

describe("the first launch (D1, D2, board 3.1)", () => {
  test("first_launch_shows_while_setup_has_not_passed", async () => {
    mountApp({ fixture: FRESH });
    const root = await machinesScreen();
    expect(root.querySelector("header")?.textContent).toContain("JARVIS");
    expect(root.querySelector("header")?.textContent).toContain("· Set up");
    const steps = within(root).getByRole("list", { name: "Set up steps" });
    expect(within(steps).getByText("1 Machines").getAttribute("aria-current")).toBe("step");
    expect(screen.queryByTestId("hive")).toBeNull();
  });

  test("a set-up store shows the HUD", async () => {
    mountApp({ fixture: seeded({ batch: null }) });
    expect(await screen.findByTestId("hive")).toBeTruthy();
    expect(screen.queryByRole("heading", { name: "Where do agents run?" })).toBeNull();
  });

  test("a_remote_tab_says_set_up_on_the_desktop", async () => {
    mountApp({ fixture: FRESH, role: "remote" });
    const line = await screen.findByText("Set up Jarvis on the desktop first.");
    const root = line.closest<HTMLElement>("[data-view]")!;
    expect(root.dataset["view"]).toBe("set-up-on-the-desktop");
    expect(within(root).queryAllByRole("button")).toHaveLength(0);
    expect(screen.queryByTestId("hive")).toBeNull();
  });

  test("this_machines_tick_is_its_setting_and_a_press_sends_it", async () => {
    const app = mountApp({ fixture: FRESH });
    await machinesScreen();
    expect((within(card("This machine")).getByRole("checkbox") as HTMLInputElement).checked).toBe(true);
    // The tick is the machine's setting, which the engine keeps (D3, D4): unticked, it shows unticked.
    app.transport.setHosts([{ ...NO_CLAUDE, settings: { ...NO_CLAUDE.settings, agents: false } }]);
    await waitFor(() => expect((within(card("This machine")).getByRole("checkbox") as HTMLInputElement).checked).toBe(false));
    // The user's press on the local machine's tick sends it at once.
    await userEvent.click(within(card("This machine")).getByRole("checkbox"));
    await waitFor(() =>
      expect(
        hostsSets(app)
          .at(-1)
          ?.hosts.map((host) => host.settings.agents),
      ).toEqual([true]),
    );
  });

  test("this_pc_with_no_agent_tool_shows_jarvis_s_untick_proposal_and_a_tick_offers_install (P5-C6, board 3.1)", async () => {
    const app = mountApp({ fixture: FRESH });
    await machinesScreen();
    app.transport.setHosts([NO_CLAUDE]);
    const box = () => within(card("This machine")).getByRole("checkbox") as HTMLInputElement;
    // The stored tick stays on; the card shows Jarvis's proposal, its reason, and no Install.
    await waitFor(() => expect(box().checked).toBe(false));
    expect(card("This machine").textContent).toContain("This machine has no agent tool: install Claude Code to run agents here.");
    expect(card("This machine").querySelector("[data-action=tool-button]")).toBeNull();
    // The user's own tick takes the machine back: no send (the stored tick is on), and Install shows.
    await userEvent.click(box());
    await waitFor(() => expect(box().checked).toBe(true));
    expect(hostsSets(app)).toEqual([]);
    const install = card("This machine").querySelector<HTMLElement>("[data-tool=claude] [data-action=tool-button]")!;
    expect(install.textContent).toBe("Install");
    await userEvent.click(install);
    await waitFor(() => expect(card("This machine").querySelector("[data-tool=claude]")!.getAttribute("data-state")).toBe("running"));
    expect(app.transport.sent.filter((request) => request.type === "tool.install")).toEqual([expect.objectContaining({ host: "This machine", tool: "claude" })]);
  });

  test("a gh sign-in from the first launch shows the fake engine's one-time code", async () => {
    const app = mountApp({ fixture: FRESH });
    await machinesScreen();
    app.transport.setHosts([{ ...LOCAL_HOST, auth: { ...LOCAL_HOST.auth!, gh: { loggedIn: false, login: null } } }]);
    const signIn = await waitFor(() => {
      const button = card("This machine").querySelector<HTMLElement>("[data-tool=gh] [data-action=tool-button]");
      expect(button).not.toBeNull();
      return button!;
    });
    expect(signIn.textContent).toBe("Sign in");
    await userEvent.click(signIn);
    await waitFor(() => expect(card("This machine").querySelector("[data-tool=gh] [data-part=tool-code]")?.textContent).toBe("ABCD-1234"));
  });

  test("an_unticked_card_says_nothing_is_installed_here", async () => {
    const app = mountApp({ fixture: FRESH });
    await machinesScreen();
    app.transport.setHostCandidates([{ distro: "Debian", hasClaude: false }]);
    await waitFor(() => expect(within(card("Debian")).getByText("Not ticked: nothing is installed here.")).toBeTruthy());
    // A press of an unticked card's tick is the user's act: it adds the machine at once.
    await userEvent.click(within(card("Debian")).getByRole("checkbox"));
    await waitFor(() =>
      expect(
        hostsSets(app)
          .at(-1)
          ?.hosts.map((host) => host.name),
      ).toEqual(["This machine", "Debian"]),
    );
  });

  test("ssh_aliases_show_test_and_add", async () => {
    const app = mountApp({ fixture: FRESH });
    const root = await machinesScreen();
    expect(within(root).getByText("No aliases in your ssh config.")).toBeTruthy();
    app.transport.setSshAliases(["build-box", "nas"]);
    const pane = await waitFor(() => root.querySelector<HTMLElement>("[data-part=ssh-aliases]")!);
    await waitFor(() => expect(within(pane).getAllByRole("button", { name: /^Test and add/ })).toHaveLength(3));
    await userEvent.click(within(pane).getByRole("button", { name: "Test and add build-box" }));
    const step = await waitFor(() => root.querySelector<HTMLElement>("[data-part=add-ssh]")!);
    expect(
      (
        within(step).getByRole("textbox", {
          name: "SSH alias",
        }) as HTMLInputElement
      ).value,
    ).toBe("build-box");
    await waitFor(() => expect(app.transport.sent.some((request) => request.type === "host.test" && request.kind.type === "ssh" && request.kind.alias === "build-box")).toBe(true));
  });

  test("continue_is_off_until_one_machine_is_ready", async () => {
    const app = mountApp({ fixture: FRESH });
    const root = await machinesScreen();
    app.transport.setHosts([NO_CLAUDE]);
    await waitFor(() =>
      expect(
        (
          within(root).getByRole("button", {
            name: "Continue",
          }) as HTMLButtonElement
        ).disabled,
      ).toBe(true),
    );
    expect(within(root).getByText("One agent tool and one code host are needed.")).toBeTruthy();
  });

  test("the_simple_case_reads_jarvis_found_everything", async () => {
    const root = await (mountApp({ fixture: FRESH }), machinesScreen());
    expect(within(root).getByText("Jarvis found everything. Nothing was changed.")).toBeTruthy();
    expect(
      (
        within(root).getByRole("button", {
          name: "Continue",
        }) as HTMLButtonElement
      ).disabled,
    ).toBe(false);
  });

  test("no_agent_tool_anywhere_names_the_plan_and_its_link", async () => {
    const app = mountApp({ fixture: FRESH });
    const root = await machinesScreen();
    expect(within(root).queryByText(/It needs a Claude plan/)).toBeNull();
    app.transport.setHosts([NO_CLAUDE]);
    const line = await within(root).findByText(/Jarvis works with Claude Code\. It needs a Claude plan\./);
    expect(within(line).getByRole("link").getAttribute("href")).toBe("https://claude.ai");
  });

  test("the_machines_screen_has_no_skip", async () => {
    const root = await (mountApp({ fixture: FRESH }), machinesScreen());
    expect(within(root).queryByRole("button", { name: /skip/i })).toBeNull();
  });

  test("a_proposed_wsl_card_is_ticked_and_says_claude_code_found_only", async () => {
    const app = mountApp({ fixture: FRESH });
    await machinesScreen();
    app.transport.setHostCandidates([UBUNTU]);
    const wsl = await waitFor(() => card("Ubuntu-24.04"));
    expect((within(wsl).getByRole("checkbox") as HTMLInputElement).checked).toBe(true);
    expect(wsl.textContent).toContain("Claude Codefound");
    expect(wsl.textContent).not.toContain("GitHub");
    // The proposal is no host: nothing was sent for it.
    expect(hostsSets(app)).toEqual([]);
    // Its untick is staged too.
    await userEvent.click(within(wsl).getByRole("checkbox"));
    expect((within(card("Ubuntu-24.04")).getByRole("checkbox") as HTMLInputElement).checked).toBe(false);
    expect(hostsSets(app)).toEqual([]);
  });

  test("the_card_names_the_helper_before_the_tick", async () => {
    const app = mountApp({ fixture: FRESH });
    await machinesScreen();
    app.transport.setHostCandidates([UBUNTU]);
    await waitFor(() => expect(within(card("Ubuntu-24.04")).getByText("Jarvis puts its helper in Ubuntu-24.04 (one file in your home folder there). It installs nothing else.")).toBeTruthy());
  });

  test("continue_sends_hosts_set_then_shows_repositories", async () => {
    const app = mountApp({ fixture: FRESH });
    const root = await machinesScreen();
    app.transport.setHostCandidates([UBUNTU]);
    await waitFor(() => card("Ubuntu-24.04"));
    await userEvent.click(within(root).getByRole("button", { name: "Continue" }));
    await waitFor(() =>
      expect(
        hostsSets(app)
          .at(-1)
          ?.hosts.map((host) => [host.name, host.kind.type]),
      ).toEqual([
        ["This machine", "local"],
        ["Ubuntu-24.04", "wsl"],
      ]),
    );
    const steps = await screen.findByRole("list", { name: "Set up steps" });
    await waitFor(() => expect(within(steps).getByText("2 Repositories").getAttribute("aria-current")).toBe("step"));
  });

  test("continue_adds_the_proposed_candidates_and_stays_until_one_is_ready", async () => {
    const app = mountApp({ fixture: FRESH });
    const root = await machinesScreen();
    app.transport.setHosts([NO_CLAUDE]);
    app.transport.setHostCandidates([UBUNTU]);
    await waitFor(() => card("Ubuntu-24.04"));
    await userEvent.click(within(root).getByRole("button", { name: "Continue" }));
    // The proposed distro is added; the local machine, with no agent tool, takes Jarvis's untick proposal (P5-C6).
    await waitFor(() =>
      expect(
        hostsSets(app)
          .at(-1)
          ?.hosts.map((host) => [host.name, host.settings.agents]),
      ).toEqual([
        ["This machine", false],
        ["Ubuntu-24.04", true],
      ]),
    );
    // The screen stays, with the new machine's card, while no machine is ready.
    await waitFor(() => expect(card("Ubuntu-24.04").dataset["kind"]).toBe("host"));
    expect(screen.getByRole("heading", { level: 1, name: "Where do agents run?" })).toBeTruthy();
    // The probe lands: the machine is ready, and the Repositories screen shows.
    app.transport.setHosts([NO_CLAUDE, WSL_HOST]);
    await screen.findByRole("heading", {
      level: 1,
      name: "Which repositories should Jarvis work in?",
    });
  });

  test("an_untick_says_the_helper_is_removed", async () => {
    const app = mountApp({ fixture: FRESH });
    await machinesScreen();
    app.transport.setHosts([LOCAL_HOST, WSL_HOST]);
    const wsl = await waitFor(() => card("Ubuntu-24.04"));
    await userEvent.click(within(wsl).getByRole("checkbox"));
    const dialog = await screen.findByRole("dialog", {
      name: "Untick Ubuntu-24.04?",
    });
    expect(dialog.textContent).toContain("Jarvis stops its helper in Ubuntu-24.04 and removes the helper file there.");
    expect(hostsSets(app)).toEqual([]);
    await userEvent.click(within(dialog).getByRole("button", { name: "Untick" }));
    await waitFor(() =>
      expect(
        hostsSets(app)
          .at(-1)
          ?.hosts.map((host) => host.name),
      ).toEqual(["This machine"]),
    );
  });

  test("the Repositories screen's Continue ends the first launch", async () => {
    const app = mountApp({ fixture: FRESH });
    const root = await machinesScreen();
    await userEvent.click(within(root).getByRole("button", { name: "Continue" }));
    await screen.findByRole("heading", {
      level: 1,
      name: "Which repositories should Jarvis work in?",
    });
    await userEvent.click(screen.getByRole("button", { name: "Continue" }));
    expect(await screen.findByTestId("hive")).toBeTruthy();
    expect(app.transport.sent.some((request) => request.type === "inbox.add" && request.doc.kind === "command" && request.doc.type === "setupPassed")).toBe(true);
  });

  // Issue #4: from 1200px, index.css clips `html`, `body` and `#root` to the window; the first launch scrolls itself there,
  // to the window's edge, as the page does below 1200px.
  test.each([
    ["wide", [1280, 720]],
    ["phone", PHONE_WINDOW],
  ] as const)("the_repositories_screen_scrolls_to_its_last_row_on_a_%s_window", async (_, size) => {
    await atWindow(size, async () => {
      const app = mountApp({ fixture: FRESH, inRoot: true });
      const root = await machinesScreen();
      await userEvent.click(within(root).getByRole("button", { name: "Continue" }));
      await screen.findByRole("heading", { level: 1, name: "Which repositories should Jarvis work in?" });
      const clones = Array.from({ length: 30 }, (_, k) => ({ repo: `acme/repo-${k}`, path: `~/Repositories/repo-${k}` }));
      app.transport.setHosts([{ ...LOCAL_HOST, clones }]);
      const last = await waitFor(() => {
        const found = root.querySelector<HTMLElement>('[data-repo="acme/repo-29"]');
        expect(found).not.toBeNull();
        return found!;
      });
      expect(last.getBoundingClientRect().top).toBeGreaterThan(window.innerHeight);
      const scroller = userScroller(last);
      expect(scroller, "a box the user can scroll holds the rows").not.toBeNull();
      expect(scroller!.scrollHeight).toBeGreaterThan(scroller!.clientHeight);
      // The scroller spans the window, its scrollbar at the window's edge; the frame keeps board 3.1's column.
      expect(scroller!.getBoundingClientRect().right).toBe(window.innerWidth);
      expect(root.getBoundingClientRect().width).toBeLessThanOrEqual(1024);
      scroller!.scrollTop = scroller!.scrollHeight;
      await waitFor(() => expect(last.getBoundingClientRect().bottom).toBeLessThanOrEqual(window.innerHeight));
    });
  });

  test("test_and_add_names_the_helper_before_the_press", async () => {
    const app = mountApp({ fixture: FRESH });
    const root = await machinesScreen();
    app.transport.setSshAliases(["build-box"]);
    const pane = await waitFor(() => {
      const found = root.querySelector<HTMLElement>("[data-part=ssh-aliases]");
      expect(found?.textContent).toContain("build-box");
      return found!;
    });
    expect(pane.textContent).toContain("Test and add puts Jarvis's helper on that machine (one file in your home folder there). It installs nothing else.");
    // Board 3.1's cyan + before each alias.
    expect(pane.querySelector("[data-part=entry-sign]")?.textContent).toBe("+");
  });

  test("nothing_was_changed_goes_once_a_test_went_out", async () => {
    const app = mountApp({ fixture: FRESH });
    const root = await machinesScreen();
    expect(within(root).getByText("Jarvis found everything. Nothing was changed.")).toBeTruthy();
    app.transport.setSshAliases(["build-box"]);
    await userEvent.click(await within(root).findByRole("button", { name: "Test and add build-box" }));
    await waitFor(() => expect(app.transport.sent.some((request) => request.type === "host.test")).toBe(true));
    await userEvent.click(within(root).getByRole("button", { name: "Cancel" }));
    await waitFor(() => expect(root.querySelector("[data-part=machines-foot]")?.textContent).toBe("One machine is enough."));
  });

  test("the_add_ssh_step_says_add_opens_only_after_a_passed_test", async () => {
    const app = mountApp({ fixture: FRESH });
    const root = await machinesScreen();
    app.transport.setSshAliases(["build-box"]);
    await userEvent.click(await within(root).findByRole("button", { name: "Test and add build-box" }));
    const step = await waitFor(() => root.querySelector<HTMLElement>("[data-part=add-ssh]")!);
    expect(step.parentElement?.textContent).toContain("Type an alias of your ssh config. Add opens only for the alias whose test passed.");
  });

  test("an_unticked_proposal_stays_out_of_continue", async () => {
    const app = mountApp({ fixture: FRESH });
    const root = await machinesScreen();
    app.transport.setHostCandidates([UBUNTU]);
    await userEvent.click(within(await waitFor(() => card("Ubuntu-24.04"))).getByRole("checkbox"));
    await userEvent.click(within(root).getByRole("button", { name: "Continue" }));
    await screen.findByRole("heading", { level: 1, name: "Which repositories should Jarvis work in?" });
    expect(hostsSets(app).some((request) => request.hosts.some((host) => host.name === "Ubuntu-24.04"))).toBe(false);
  });

  test("an_edit_while_one_is_sent_is_refused_aloud", async () => {
    const app = mountApp({ fixture: FRESH });
    const root = await machinesScreen();
    const release = app.transport.hold();
    await userEvent.click(within(card("This machine")).getByRole("button", { name: "More agents on This machine" }));
    await userEvent.click(within(card("This machine")).getByRole("checkbox"));
    expect(await within(root).findByText("The last change is still on its way. Press again once it lands.")).toBeTruthy();
    release();
    await waitFor(() => expect(hostsSets(app)).toHaveLength(1));
  });

  test("recheck_is_pressed_while_it_works_and_sends_once", async () => {
    const app = mountApp({ fixture: FRESH });
    const root = await machinesScreen();
    const release = app.transport.hold();
    const recheck = within(root).getByRole("button", { name: "Re-check" });
    await userEvent.click(recheck);
    const pressed = within(root).getByRole("button", { name: "Re-checking…" });
    expect(pressed.getAttribute("aria-disabled")).toBe("true");
    // `aria-disabled` keeps the focus and the click: a second press reaches the handler, which sends nothing.
    pressed.click();
    release();
    await within(root).findByRole("button", { name: "Re-check" });
    expect(app.transport.sent.filter((request) => request.type === "host.rescan")).toHaveLength(1);
  });
});
