import { act, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, expect, test } from "vitest";
import "../../index.css";
import { unmountAll } from "../test-support";
import { ReloadButton } from "./ReloadButton";

afterEach(unmountAll);

test("ReloadButton is the page's Reload: one worded button that reloads the page", async () => {
  let reloads = 0;
  render(<ReloadButton reload={() => (reloads += 1)} />);

  const button = screen.getByRole("button", { name: "Reload" });
  expect(button.dataset["action"]).toBe("page-reload");
  expect(button.getAttribute("type")).toBe("button");
  await act(async () => fireEvent.click(button));

  expect(reloads).toBe(1);
});
