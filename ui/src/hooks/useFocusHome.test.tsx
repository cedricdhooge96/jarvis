import { render, screen, waitFor } from "@testing-library/react";
import { useRef } from "react";
import { userEvent } from "vitest/browser";
import { afterEach, expect, test } from "vitest";
import { unmountAll } from "../components/test-support";
import { useFocusHome } from "./useFocusHome";

afterEach(unmountAll);

function Panel({ retry, skip }: { retry: "live" | "queued"; skip: boolean }) {
  const ref = useRef<HTMLElement>(null);
  useFocusHome(ref);
  return (
    <section ref={ref} aria-label="Feature" tabIndex={-1} data-focus-home>
      <button type="button" disabled={retry === "queued"}>
        {retry === "live" ? "Retry" : "Retry queued"}
      </button>
      {skip ? <button type="button">Skip</button> : null}
    </section>
  );
}

/** The hook's MutationObserver has seen what the render changed: its callback was queued first. */
function mutationsSeen(): Promise<void> {
  return new Promise((resolve) => queueMicrotask(resolve));
}

test("useFocusHome keeps the focus in the region when the focused control turns disabled", async () => {
  const { rerender } = render(<Panel retry="live" skip />);
  screen.getByRole("button", { name: "Retry" }).focus();

  rerender(<Panel retry="queued" skip />);

  await waitFor(() => expect(document.activeElement).toBe(screen.getByRole("region", { name: "Feature" })));
});

test("useFocusHome keeps the focus in the region when the focused control goes", async () => {
  const { rerender } = render(<Panel retry="live" skip />);
  screen.getByRole("button", { name: "Skip" }).focus();

  rerender(<Panel retry="live" skip={false} />);

  await waitFor(() => expect(document.activeElement).toBe(screen.getByRole("region", { name: "Feature" })));
});

test("useFocusHome leaves the focus alone while the focused control stays", async () => {
  const { rerender } = render(<Panel retry="live" skip />);
  const skip = screen.getByRole("button", { name: "Skip" });
  skip.focus();

  rerender(<Panel retry="queued" skip />);
  await mutationsSeen();

  expect(document.activeElement).toBe(skip);
});

test("useFocusHome leaves the focus alone once the viewer clicked away from the control", async () => {
  const { rerender } = render(
    <>
      <Panel retry="live" skip />
      <p>Blank space</p>
    </>,
  );
  const retry = screen.getByRole("button", { name: "Retry" });
  retry.focus();
  await userEvent.click(screen.getByText("Blank space"));
  expect(document.activeElement).toBe(document.body);

  rerender(
    <>
      <Panel retry="queued" skip />
      <p>Blank space</p>
    </>,
  );
  await mutationsSeen();

  expect(document.activeElement).toBe(document.body);
});
