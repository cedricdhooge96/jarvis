import { act, fireEvent, render, waitFor, within } from "@testing-library/react";
import { page, userEvent } from "vitest/browser";
import { afterEach, describe, expect, test, vi } from "vitest";
import "../../index.css";
import { itemOf, viewOf } from "../../model/settings/test-support";
import type { UpdateStatus } from "../../model/settings/update";
import { clockTime } from "../../model/time";
import { PROTOCOL_VERSION } from "../../protocol/version";
import { fixedClock } from "../../store/clock";
import type { AboutPaths, ShellApi } from "../../transport/shell";
import { DESKTOP_WINDOW, fakeShell, unmountAll } from "../test-support";
import { AboutSection, type AboutSectionProps } from "./AboutSection";

const VIEWPORT = [window.innerWidth, window.innerHeight] as const;

afterEach(async () => {
  unmountAll();
  await page.viewport(...VIEWPORT);
});

const NOW = "2026-10-29T10:30:00Z";
const AGENT = {
  model: "Opus 5.5",
  modelId: "claude-opus-5-5",
  effort: "high",
  fiveHour: { usedPercentage: 42, resetsAt: "2026-10-29T12:20:00.000Z" },
  sevenDay: { usedPercentage: 17, resetsAt: "2026-11-02T09:00:00.000Z" },
  at: "2026-10-29T10:28:00.000Z",
};
/** An Item whose agent is at work: an update's restart would stop it. */
const AT_WORK = itemOf("acme-demo-12", { worker: { state: "working", port: null } });
const DATA_DIR = "/home/reviewer-a/.local/share/dev.jarvis.hud";
const LOG_PATH = `${DATA_DIR}/logs/Jarvis.log`;

/** A promise the test settles by hand. */
function held<T>() {
  let resolve!: (value: T) => void;
  let reject!: (error: unknown) => void;
  const promise = new Promise<T>((yes, no) => {
    resolve = yes;
    reject = no;
  });
  return { promise, resolve, reject };
}

/** A shell whose `about()` waits until the test settles it, counting each call. */
function heldShell() {
  const about = held<AboutPaths>();
  const calls = { about: 0 };
  const shell: ShellApi = {
    ...fakeShell().shell,
    about: () => {
      calls.about += 1;
      return about.promise;
    },
  };
  return { shell, calls, about };
}

function mount(fields: Partial<AboutSectionProps> = {}) {
  const props: AboutSectionProps = {
    view: viewOf({ usage: AGENT }),
    clock: fixedClock(NOW),
    shell: fakeShell().shell,
    ...fields,
  };
  const view = render(<AboutSection {...props} />);
  return { view, props };
}

const section = () => document.querySelector<HTMLElement>("[data-part=about]")!;
/** Each fact's term and value, as the section shows them. */
const facts = () =>
  [...section().querySelectorAll<HTMLElement>("[data-part=about-facts] dt")].map((term) => [term.textContent, term.nextElementSibling?.textContent ?? null] as const);
const factOf = (term: string) => [...section().querySelectorAll<HTMLElement>("[data-part=about-facts] dt")].find((each) => each.textContent === term)?.nextElementSibling as HTMLElement | undefined;

describe("About on a desktop", () => {
  test("its heading, lead and facts: engine, protocol, GitHub, the agent's windows and the shell's two paths", async () => {
    mount();

    expect(within(section()).getByRole("heading", { name: "About" })).toBeTruthy();
    expect(within(section()).getByText("What is running.")).toBeTruthy();
    await waitFor(() => expect(factOf("Log")?.textContent).toBe(LOG_PATH));
    expect(facts()).toEqual([
      ["Engine", "v0.4.0"],
      ["Protocol", String(PROTOCOL_VERSION)],
      ["GitHub", "ok"],
      ["Agent windows", "5 h: 42 % · 7 d: 17 %"],
      ["Updates", "Up to date (v0.2.0)"],
      ["Data folder", DATA_DIR],
      ["Log", LOG_PATH],
    ]);
  });

  test("the paths read … while the shell answers, and its refusal when it refuses; it is asked once", async () => {
    const held = heldShell();
    mount({ shell: held.shell });

    const reading = [factOf("Data folder")?.textContent, factOf("Log")?.textContent];
    await act(async () => held.about.reject("no app data folder"));

    expect(reading).toEqual(["…", "…"]);
    expect(factOf("Data folder")?.textContent).toBe("could not read: no app data folder");
    expect(factOf("Log")?.textContent).toBe("could not read: no app data folder");
    expect(held.calls.about).toBe(1);
  });

  test("GitHub limited reads its resource and its reset in the attention tone; unreachable its word and reason in the danger tone", () => {
    mount({ view: viewOf({ github: { state: "limited", resource: "graphql", until: "2026-10-29T11:05:00Z" } }) });
    const limited = factOf("GitHub")!;
    const limitedText = limited.textContent;
    const limitedTone = limited.querySelector<HTMLElement>("[data-tone]")?.dataset["tone"];
    unmountAll();
    mount({ view: viewOf({ github: { state: "unreachable", since: "2026-10-29T10:00:00Z", reason: "connection refused" } }) });
    const unreachable = factOf("GitHub")!;

    expect([limitedText, limitedTone]).toEqual([`limited: graphql until ${clockTime("2026-10-29T11:05:00Z")}`, "attention"]);
    expect([unreachable.textContent, unreachable.querySelector<HTMLElement>("[data-tone]")?.dataset["tone"]]).toEqual(["unreachable: connection refused", "danger"]);
  });

  test("with no agent windows, or no engine version yet, the facts say so or leave the windows out", () => {
    mount({ view: viewOf({ usage: null, engineVersion: null }) });

    expect(factOf("Agent windows")).toBeUndefined();
    expect(factOf("Engine")?.textContent).toBe("not read yet");
  });

  test("before the first snapshot GitHub is not read yet either, muted: no green ok", () => {
    mount({ view: viewOf({ engineVersion: null, github: null }) });
    const github = factOf("GitHub")!;

    expect([github.textContent, github.querySelector<HTMLElement>("[data-tone]")?.dataset["tone"]]).toEqual(["not read yet", "inactive"]);
  });

  test("an about() answer that comes once the section is gone changes nothing and warns of nothing", async () => {
    const held = heldShell();
    const errors = vi.spyOn(console, "error");
    const { view } = mount({ shell: held.shell });

    view.unmount();
    await act(async () => held.about.resolve({ dataDir: DATA_DIR, logPath: LOG_PATH }));

    expect(errors).not.toHaveBeenCalled();
    expect(section()).toBeNull();
    errors.mockRestore();
  });

  test("the paths and the facts fit a desktop's main: three a row", async () => {
    await page.viewport(...DESKTOP_WINDOW);
    mount();
    await waitFor(() => expect(factOf("Log")?.textContent).toBe(LOG_PATH));

    const tops = ["Engine", "Protocol", "GitHub"].map((term) => within(section()).getByText(term).getBoundingClientRect().top);
    expect(new Set(tops).size).toBe(1);
  });

  test("up to date: no action, no button at all (Restart the engine and Quit are Quit's)", async () => {
    mount();
    await waitFor(() => expect(factOf("Updates")?.textContent).toBe("Up to date (v0.2.0)"));

    expect(section().querySelector("button:not([data-action=toggle-help])")).toBeNull();
    expect(section().querySelector("[data-action=restart-engine]")).toBeNull();
    expect(section().querySelector("[data-action=quit]")).toBeNull();
  });
});

describe("About on a remote tab (Review Focus 5)", () => {
  test("the same facts but the paths, and no action: Forget is Sign out's", () => {
    mount({ shell: null, view: viewOf({ role: "remote", usage: AGENT }) });

    expect(within(section()).getByRole("heading", { name: "About" })).toBeTruthy();
    expect(within(section()).getByText("What is running.")).toBeTruthy();
    expect(facts().map(([term]) => term)).toEqual(["Engine", "Protocol", "GitHub", "Agent windows"]);
    expect(section().querySelector("button:not([data-action=toggle-help])")).toBeNull();
    expect(section().querySelector("[data-action=forget-device]")).toBeNull();
  });
});

describe("Updates on a desktop (plan 4, Task 5)", () => {
  const AVAILABLE = { state: "available", current: "0.2.0", version: "0.2.1", notes: null } as const;
  const line = () => section().querySelector<HTMLElement>("[data-part=update-line]");
  const action = (name: string) => section().querySelector<HTMLButtonElement>(`[data-action=${name}]`);
  const installQuestion = () => document.querySelector<HTMLDialogElement>("[data-part=update-install-dialog]");

  test("the check runs once when About opens, not again on a new view or render", async () => {
    const fake = fakeShell();
    const { view, props } = mount({ shell: fake.shell });
    await waitFor(() => expect(line()?.textContent).toBe("Up to date (v0.2.0)"));

    view.rerender(<AboutSection {...props} view={viewOf({ engineVersion: "0.4.1" })} />);
    view.rerender(<AboutSection {...props} view={viewOf({ usage: null })} />);
    await act(async () => {});

    expect(fake.calls.updateCheck).toBe(1);
  });

  test("while it checks the line says so, muted; a refused check reads its reason and Retry checks again", async () => {
    const fake = fakeShell();
    fake.update.status = { refusal: "the shell did not answer" };
    mount({ shell: fake.shell });
    const checking = [line()?.textContent, line()?.dataset["tone"]];
    await waitFor(() => expect(line()?.textContent).toBe("Cannot check for updates: the shell did not answer"));

    expect(checking).toEqual(["Checking for updates…", "inactive"]);
    expect(line()?.dataset["tone"]).toBe("danger");
    fake.update.status = { state: "upToDate", current: "0.2.0" };
    await userEvent.click(action("update-retry")!);
    await waitFor(() => expect(line()?.textContent).toBe("Up to date (v0.2.0)"));
    expect(fake.calls.updateCheck).toBe(2);
  });

  test.each([
    [{ state: "noBuild", version: "0.2.1" } as const, "No build for this machine in v0.2.1", null],
    [{ state: "unreachable", reason: "the connection was refused" } as const, "Cannot reach GitHub: the connection was refused", "update-retry"],
    [{ state: "rateLimited", until: "2026-10-29T11:05:00Z" } as const, `GitHub rate limit: try after ${clockTime("2026-10-29T11:05:00Z")}`, "update-retry"],
    [AVAILABLE, "v0.2.1 is ready", "update-install"],
  ])("%o reads its line and offers its one action", async (status, text, only) => {
    const fake = fakeShell();
    fake.update.status = status;
    mount({ shell: fake.shell });
    await waitFor(() => expect(line()?.textContent).toBe(text));

    const actions = [...section().querySelectorAll<HTMLElement>("[data-part=about-facts] button")].map((button) => button.dataset["action"]);
    expect(actions).toEqual(only === null ? [] : [only]);
  });

  test("Retry on GitHub unreachable checks again", async () => {
    const fake = fakeShell();
    fake.update.status = { state: "unreachable", reason: "the connection was refused" };
    mount({ shell: fake.shell });
    await waitFor(() => expect(action("update-retry")).not.toBeNull());
    fake.update.status = AVAILABLE;

    await userEvent.click(action("update-retry")!);

    await waitFor(() => expect(line()?.textContent).toBe("v0.2.1 is ready"));
    expect(fake.calls.updateCheck).toBe(2);
  });

  test("only the newest check's answer lands: an older one that comes late changes nothing", async () => {
    const first = held<UpdateStatus>();
    const second = held<UpdateStatus>();
    const answers: Promise<UpdateStatus>[] = [Promise.resolve({ state: "unreachable", reason: "the connection was refused" }), first.promise, second.promise];
    const shell: ShellApi = { ...fakeShell().shell, updateCheck: () => answers.shift()! };
    mount({ shell });
    await waitFor(() => expect(action("update-retry")).not.toBeNull());
    const retry = action("update-retry")!;
    // Two presses in one tick, before the line reads Checking…: two checks run at once.
    act(() => {
      retry.click();
      retry.click();
    });
    await act(async () => second.resolve({ state: "upToDate", current: "0.2.0" }));

    await act(async () => first.resolve(AVAILABLE));

    expect(line()?.textContent).toBe("Up to date (v0.2.0)");
  });

  test("Install with no live Run installs at once, one call for two presses", async () => {
    const fake = fakeShell();
    fake.update.status = AVAILABLE;
    const install = held<void>();
    const shell: ShellApi = {
      ...fake.shell,
      updateInstall: () => {
        fake.calls.updateInstall += 1;
        return install.promise;
      },
    };
    mount({ shell, view: viewOf({ items: [] }) });
    await waitFor(() => expect(action("update-install")).not.toBeNull());

    await userEvent.click(action("update-install")!);
    // Installing… is aria-disabled: the browser's click still reaches it.
    fireEvent.click(action("update-install")!);

    expect(fake.calls.updateInstall).toBe(1);
    expect(installQuestion()?.open ?? false).toBe(false);
    expect(action("update-install")?.textContent).toBe("Installing…");
  });

  test("Install while an agent is at work asks first and sends nothing until Yes; Cancel sends nothing", async () => {
    const fake = fakeShell();
    fake.update.status = AVAILABLE;
    mount({ shell: fake.shell, view: viewOf({ items: [AT_WORK] }) });
    await waitFor(() => expect(action("update-install")).not.toBeNull());

    await userEvent.click(action("update-install")!);
    const asked = installQuestion()!;
    expect(asked.open).toBe(true);
    expect(within(asked).getByRole("heading").textContent).toBe("Agents are working. Install v0.2.1 and restart?");
    expect(asked.querySelector("[data-part=confirm-detail]")?.textContent).toBe("The agents keep running.");
    expect(fake.calls.updateInstall).toBe(0);
    await userEvent.click(asked.querySelector<HTMLElement>("[data-action=cancel]")!);
    expect(fake.calls.updateInstall).toBe(0);

    await userEvent.click(action("update-install")!);
    await userEvent.click(installQuestion()!.querySelector<HTMLElement>("[data-action=confirm]")!);
    expect(fake.calls.updateInstall).toBe(1);
  });

  test("a refused install reads its reason, and Retry checks again", async () => {
    const fake = fakeShell();
    fake.update.status = AVAILABLE;
    fake.update.installRefusal = "the download failed";
    mount({ shell: fake.shell, view: viewOf({ items: [] }) });
    await waitFor(() => expect(action("update-install")).not.toBeNull());

    await userEvent.click(action("update-install")!);

    await waitFor(() => expect(line()?.textContent).toBe("Not installed: the download failed"));
    await userEvent.click(action("update-retry")!);
    await waitFor(() => expect(line()?.textContent).toBe("v0.2.1 is ready"));
    expect(fake.calls.updateCheck).toBe(2);
  });

  test("about_has_no_token_field", async () => {
    // The release repository is public (D18, board 7.3): no token row, no Save, no Clear, and no token asked of the shell.
    const fake = fakeShell();
    fake.update.status = { state: "unreachable", reason: "GitHub found no release" };
    mount({ shell: fake.shell });
    await waitFor(() => expect(line()?.textContent).toBe("GitHub found no release"));

    expect(section().querySelector("input")).toBeNull();
    expect(section().querySelector("[data-action^=update-token]")).toBeNull();
    expect(section().textContent).not.toMatch(/token/i);
    expect(Object.keys(fake.shell).filter((name) => /token/i.test(name))).toEqual([]);
    expect([...section().querySelectorAll<HTMLElement>("[data-part=about-facts] button")].map((button) => button.dataset["action"])).toEqual(["update-retry"]);
  });

  test.each([
    [{ state: "upToDate", current: "0.3.0" } as const, "Up to date (v0.3.0)", "success"],
    [{ state: "available", current: "0.3.0", version: "0.3.1", notes: null } as const, "v0.3.1 is ready", "attention"],
    [{ state: "noBuild", version: "0.3.1" } as const, "No build for this machine in v0.3.1", "inactive"],
    [{ state: "unreachable", reason: "dns" } as const, "Cannot reach GitHub: dns", "danger"],
    [{ state: "rateLimited", until: "2026-10-29T10:30:00Z" } as const, `GitHub rate limit: try after ${clockTime("2026-10-29T10:30:00Z")}`, "attention"],
    [{ state: "unreachable", reason: "GitHub found no release" } as const, "GitHub found no release", "danger"],
  ])("about_shows_the_updates_lines_of_board_7_3: %o", async (status, text, tone) => {
    const fake = fakeShell();
    fake.update.status = status;
    mount({ shell: fake.shell });

    await waitFor(() => expect(line()?.textContent).toBe(text));
    expect(line()?.dataset["tone"]).toBe(tone);
  });

  test("two presses of Install in one tick, before it shows Installing…, send one install", async () => {
    const fake = fakeShell();
    fake.update.status = AVAILABLE;
    const shell: ShellApi = {
      ...fake.shell,
      updateInstall: () => {
        fake.calls.updateInstall += 1;
        return new Promise<void>(() => undefined);
      },
    };
    mount({ shell, view: viewOf({ items: [] }) });
    await waitFor(() => expect(action("update-install")).not.toBeNull());
    const install = action("update-install")!;

    act(() => {
      install.click();
      install.click();
    });

    expect(fake.calls.updateInstall).toBe(1);
  });

  test("an agent that starts after About opened is asked about at the press", async () => {
    const fake = fakeShell();
    fake.update.status = AVAILABLE;
    const { view, props } = mount({ shell: fake.shell, view: viewOf({ items: [] }) });
    await waitFor(() => expect(action("update-install")).not.toBeNull());

    view.rerender(<AboutSection {...props} view={viewOf({ items: [AT_WORK] })} />);
    await userEvent.click(action("update-install")!);

    expect(installQuestion()?.open).toBe(true);
    expect(fake.calls.updateInstall).toBe(0);
  });

  test("an answer that comes once the section is gone changes nothing and warns of nothing", async () => {
    const check = held<UpdateStatus>();
    const errors = vi.spyOn(console, "error");
    const shell: ShellApi = { ...fakeShell().shell, updateCheck: () => check.promise };
    const { view } = mount({ shell });

    view.unmount();
    await act(async () => check.resolve(AVAILABLE));

    expect(errors).not.toHaveBeenCalled();
    expect(section()).toBeNull();
    errors.mockRestore();
  });
});
