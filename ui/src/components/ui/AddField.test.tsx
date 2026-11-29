import { render, screen } from "@testing-library/react";
import { useState } from "react";
import { userEvent } from "vitest/browser";
import { afterEach, expect, test } from "vitest";
import "../../index.css";
import { unmountAll } from "../test-support";
import { AddField } from "./AddField";

afterEach(unmountAll);

function Field({ added, error = null }: { added: string[]; error?: string | null }) {
  const [text, setText] = useState("");
  return (
    <AddField
      label="Add a command"
      placeholder="A command"
      value={text}
      onValueChange={setText}
      error={error}
      button="Add"
      action="add-allowed"
      note="A typed command is a prefix."
      onAdd={() => {
        added.push(text);
        setText("");
      }}
    />
  );
}

test("AddField adds the typed text with its button or with Enter, and the field is empty again", async () => {
  const added: string[] = [];
  render(<Field added={added} />);
  const field = screen.getByRole("textbox", { name: "Add a command" }) as HTMLInputElement;

  await userEvent.type(field, "pnpm build");
  await userEvent.click(screen.getByRole("button", { name: "Add" }));
  await userEvent.type(field, "pnpm test{Enter}");

  expect(added).toEqual(["pnpm build", "pnpm test"]);
  expect(field.value).toBe("");
  expect(screen.getByText("A typed command is a prefix.")).toBeTruthy();
});

test("a refusal shows under the field and marks it invalid", () => {
  render(<Field added={[]} error="No wildcards." />);

  expect(screen.getByText("No wildcards.")).toBeTruthy();
  expect(screen.getByRole("textbox", { name: "Add a command" }).getAttribute("aria-invalid")).toBe("true");
});
