import { render, screen, waitFor } from "@testing-library/react";
import { userEvent } from "vitest/browser";
import { afterEach, expect, test } from "vitest";
import "../index.css";
import { Brief } from "./Brief";
import { SAMPLES, unmountAll } from "./test-support";

afterEach(unmountAll);

test("Brief offers no More for a description that fits its three lines", async () => {
  render(<Brief itemId="acme-demo-111" text="Fix the date picker in Safari." />);
  await document.fonts.ready;

  await waitFor(() => expect(screen.queryByRole("button")).toBeNull());
  expect(document.querySelector<HTMLButtonElement>("[data-action=toggle-brief]")?.hidden).toBe(true);
});

test("Brief keeps the focus on its toggle through More and Less", async () => {
  const text = SAMPLES.item.tldr ?? "";
  render(
    <div style={{ width: 200 }}>
      <Brief itemId="acme-demo-101" text={text} />
    </div>,
  );
  const more = await screen.findByRole("button", { name: "More ▾" });
  more.focus();

  await userEvent.keyboard("{Enter}");
  expect(more.textContent).toBe("Less ▴");
  await userEvent.keyboard("{Enter}");

  expect(more.textContent).toBe("More ▾");
  expect(more.hidden).toBe(false);
  expect(document.activeElement).toBe(more);
});
