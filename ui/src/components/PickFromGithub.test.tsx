import { render, screen, waitFor, within } from "@testing-library/react";
import { createRef } from "react";
import { userEvent } from "vitest/browser";
import { afterEach, describe, expect, test } from "vitest";
import "../index.css";
import type { RepoChoice } from "../protocol/generated/RepoChoice";
import type { Request } from "../protocol/generated/Request";
import { PickFromGithub } from "./PickFromGithub";
import type { Send } from "./send";
import { unmountAll } from "./test-support";

afterEach(unmountAll);

const CHOICES: RepoChoice[] = [
  { repo: "acme/new", push: true, private: true },
  { repo: "acme/site", push: true, private: false },
];

function mount(answer: (query: string | null) => { ok: true; result: unknown } | { ok: false; message: string }) {
  const sent: Extract<Request, { type: "github.repos" }>[] = [];
  const send: Send = async (request) => {
    if (request.type !== "github.repos") {
      throw new Error(`unexpected ${request.type}`);
    }
    sent.push(request);
    const outcome = answer(request.query);
    return outcome.ok ? { req: request.req, ok: true, rev: 1, result: outcome.result } : { req: request.req, ok: false, rev: 1, error: { code: "io", message: outcome.message } };
  };
  const picks: string[][] = [];
  const closes: number[] = [];
  render(<PickFromGithub open send={send} onPick={(repos) => picks.push([...repos])} onClose={() => closes.push(1)} returnFocus={createRef<HTMLElement>()} />);
  return { sent, picks, closes };
}

describe("Pick from GitHub (board 3.4, C10)", () => {
  test("pick_from_github_lists_push_repositories", async () => {
    const { sent, picks } = mount((query) => ({ ok: true, result: query === null ? CHOICES : CHOICES.filter((each) => each.repo.includes(query)) }));
    const dialog = await screen.findByRole("dialog", { name: "Pick from GitHub" });
    // The list is the engine's answer, in its order (newest push first): nothing is ticked by itself.
    await waitFor(() => expect(within(dialog).getAllByRole("checkbox").map((box) => (box as HTMLInputElement).checked)).toEqual([false, false]));
    expect(dialog.textContent).toContain("acme/new · private");
    expect(sent[0]?.query).toBeNull();
    await userEvent.type(within(dialog).getByRole("textbox", { name: "Search your repositories" }), "site");
    await userEvent.click(within(dialog).getByRole("button", { name: "Search" }));
    await waitFor(() => expect(within(dialog).getAllByRole("checkbox")).toHaveLength(1));
    expect(sent.at(-1)?.query).toBe("site");
    await userEvent.click(within(dialog).getByRole("checkbox"));
    await userEvent.click(within(dialog).getByRole("button", { name: "Add 1" }));
    expect(picks).toEqual([["acme/site"]]);
  });

  test("a repository the user may not push to says so", async () => {
    mount(() => ({ ok: true, result: [{ repo: "acme/docs", push: false, private: false }] }));
    const dialog = await screen.findByRole("dialog", { name: "Pick from GitHub" });
    await waitFor(() => expect(dialog.textContent).toContain("acme/docs · read only: Jarvis cannot open a PR here"));
  });

  test("it says what it lists, and Cancel drops the ticks (review M4)", async () => {
    const { closes } = mount(() => ({ ok: true, result: CHOICES }));
    const dialog = await screen.findByRole("dialog", { name: "Pick from GitHub" });
    expect(dialog.textContent).toContain("Your repositories, newest push first.");
    await userEvent.click((await within(dialog).findAllByRole("checkbox"))[0]!);
    expect(within(dialog).getByRole("button", { name: "Add 1" })).toBeTruthy();
    await userEvent.click(within(dialog).getByRole("button", { name: "Cancel" }));
    expect(closes).toHaveLength(1);
    await waitFor(() => expect(within(dialog).getAllByRole("checkbox").map((box) => (box as HTMLInputElement).checked)).toEqual([false, false]));
  });

  test("a refused list shows the engine's reason", async () => {
    mount(() => ({ ok: false, message: "GitHub's rate limit: try again at 10:42" }));
    const dialog = await screen.findByRole("dialog", { name: "Pick from GitHub" });
    await waitFor(() => expect(dialog.textContent).toContain("GitHub's rate limit: try again at 10:42"));
  });
});
