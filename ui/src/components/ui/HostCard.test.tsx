import { render, screen } from "@testing-library/react";
import { useState } from "react";
import { userEvent } from "vitest/browser";
import { afterEach, expect, test } from "vitest";
import "../../index.css";
import { atWindow, DESKTOP_WINDOW, PHONE_WINDOW, unmountAll } from "../test-support";
import { Button } from "./Button";
import { HostCard } from "./HostCard";
import { TextField } from "./TextField";

afterEach(unmountAll);

function Card({ tone = "plain", startOpen = false }: { tone?: "plain" | "danger"; startOpen?: boolean }) {
  const [expanded, setExpanded] = useState(startOpen);
  return (
    <ul>
      <HostCard tone={tone} expanded={expanded} onToggle={() => setExpanded(!expanded)} data-host="acme-box">
        <HostCard.Head place={2} name="acme-box" toggle={{ label: "Details of acme-box", "data-action": "toggle-host" }} actions={{ machine: "acme-box", buttons: <Button>Rescan</Button> }}>
          <HostCard.Kind>ssh</HostCard.Kind>
          <HostCard.State tone={tone === "danger" ? "danger" : "success"} data-part="host-state">
            {tone === "danger" ? "unreachable since 09:58" : "connected"}
          </HostCard.State>
        </HostCard.Head>
        {tone === "danger" ? <HostCard.Reason>ssh: connect to host acme-box port 22: Connection timed out</HostCard.Reason> : null}
        <HostCard.Body>
          <HostCard.Column label="Clone folders">
            <p>/home/reviewer-a/Repositories</p>
          </HostCard.Column>
          <HostCard.Column label="Tools and logins">
            <p>claude</p>
          </HostCard.Column>
          <HostCard.Column label="QA address">
            <p>none</p>
          </HostCard.Column>
        </HostCard.Body>
      </HostCard>
    </ul>
  );
}

const card = () => document.querySelector<HTMLElement>("[data-host=acme-box]")!;
const toggle = () => screen.getByRole("button", { name: "Details of acme-box" });

test("a list item whose head names the host, its place and kind, with its own buttons beside the toggle", () => {
  render(<Card />);
  expect(card().parentElement?.localName).toBe("li");
  expect(card().textContent).toContain("2");
  expect(card().textContent).toContain("acme-box");
  expect(card().querySelector("[data-part=host-state]")?.textContent).toBe("connected");
  expect(screen.getByRole("button", { name: "Rescan" })).toBeTruthy();
  // Its buttons are one group, named for the machine (issue #60).
  expect(screen.getByRole("group", { name: "Actions of acme-box" }).contains(screen.getByRole("button", { name: "Rescan" }))).toBe(true);
  expect(toggle().dataset["action"]).toBe("toggle-host");
});

test("shut, its body is not in the page; the toggle opens it and says so", async () => {
  render(<Card />);
  expect(toggle().getAttribute("aria-expanded")).toBe("false");
  expect(screen.queryByText("Clone folders")).toBeNull();

  await userEvent.click(toggle());

  expect(toggle().getAttribute("aria-expanded")).toBe("true");
  const body = document.getElementById(toggle().getAttribute("aria-controls")!);
  expect(body?.textContent).toContain("Clone folders");
  expect(body?.textContent).toContain("QA address");
});

test("a host that needs the user has a red edge and tint, and its reason under the head", () => {
  render(<Card />);
  render(<Card tone="danger" />);
  const [quiet, red] = [...document.querySelectorAll<HTMLElement>("[data-host=acme-box]")].map((each) => getComputedStyle(each));
  expect(red!.borderTopColor).not.toBe(quiet!.borderTopColor);
  expect(red!.backgroundColor).not.toBe(quiet!.backgroundColor);
  expect(screen.getByText("ssh: connect to host acme-box port 22: Connection timed out")).toBeTruthy();
});

test("the state shows in capitals, its words as the rule gives them", () => {
  render(<Card />);
  const state = card().querySelector<HTMLElement>("[data-part=host-state]")!;
  expect([state.textContent, getComputedStyle(state).textTransform]).toEqual(["connected", "uppercase"]);
});

test("a bare field in a column keeps its own height", async () => {
  render(
    <ul>
      <HostCard tone="plain" expanded onToggle={() => {}}>
        <HostCard.Head place={1} name="This PC" toggle={{ label: "Details of This PC" }}>
          <HostCard.Kind>local</HostCard.Kind>
        </HostCard.Head>
        <HostCard.Body>
          <HostCard.Column label="Clone folders">
            {Array.from({ length: 8 }, (_, at) => (
              <p key={at}>/home/reviewer-a/Repositories/{at}</p>
            ))}
          </HostCard.Column>
          <HostCard.Column label="QA address">
            <TextField label="QA address" labelLook="hidden" defaultValue="" />
          </HostCard.Column>
        </HostCard.Body>
      </HostCard>
    </ul>,
  );
  await atWindow(DESKTOP_WINDOW, () => expect(screen.getByRole("textbox").getBoundingClientRect().height).toBeLessThan(60));
});

test("the open body's columns sit side by side on a desktop and stack on the phone", async () => {
  render(<Card startOpen />);
  const columns = () => [...document.getElementById(toggle().getAttribute("aria-controls")!)!.children].map((column) => column.getBoundingClientRect());
  await atWindow(DESKTOP_WINDOW, () => {
    const [first, second] = columns();
    expect(second!.top).toBe(first!.top);
  });
  await atWindow(PHONE_WINDOW, () => {
    const [first, second] = columns();
    expect(second!.top).toBeGreaterThan(first!.top);
  });
});

test("inset in a machine card (board 3.9): no list item, no box, no name or place of its own, a rule above it and its facts, red inside when the host needs the user", () => {
  render(
    <div>
      <HostCard frame="inset" tone="plain" expanded={false} onToggle={() => {}} data-host="inset-box">
        <HostCard.Head toggle={{ label: "Details of inset-box" }}>
          <HostCard.Fact label="Clone folder">~/src</HostCard.Fact>
        </HostCard.Head>
      </HostCard>
      <HostCard frame="inset" tone="danger" expanded={false} onToggle={() => {}} data-host="down-box">
        <HostCard.Head place={2} toggle={{ label: "Details of down-box" }}>
          <HostCard.Kind>ssh</HostCard.Kind>
        </HostCard.Head>
      </HostCard>
    </div>,
  );
  const inset = document.querySelector<HTMLElement>("[data-host=inset-box]")!;
  expect(inset.parentElement?.localName).toBe("div");
  // Its toggle's hidden name says whose details; no name is shown beside the place.
  expect(inset.querySelector("[data-part=card-name], strong")).toBeNull();
  expect(inset.textContent?.replace("Details of inset-box", "")).toBe("+Clone folder~/src");
  const style = getComputedStyle(inset);
  expect([style.borderTopWidth, style.borderLeftWidth]).toEqual(["1px", "0px"]);
  expect(getComputedStyle(inset).backgroundColor).toBe("rgba(0, 0, 0, 0)");
  expect(getComputedStyle(document.querySelector<HTMLElement>("[data-host=down-box]")!).borderTopColor).toBe("rgb(255, 90, 102)");
});

// Issue #60: a machine's actions sit together at the footer line's end; on a phone they take a line of their own, each
// button sharing it, so a short word ("Up") is still a 44px target.
test("on a phone the card's actions take a line of their own, each a 44px target at least", async () => {
  render(
    <ul>
      <HostCard tone="plain" frame="inset" expanded={false} onToggle={() => undefined} data-host="acme-box">
        <HostCard.Head
          toggle={{ label: "Details of acme-box", word: "Details", "data-action": "toggle-host" }}
          actions={{
            machine: "acme-box",
            buttons: (
              <>
                <Button>Rescan</Button>
                <Button>Up</Button>
                <Button>Down</Button>
                <Button>Test</Button>
              </>
            ),
          }}
        >
          <HostCard.State tone="success">connected</HostCard.State>
        </HostCard.Head>
      </HostCard>
    </ul>,
  );
  await atWindow(PHONE_WINDOW, () => {
    const buttons = screen.getAllByRole("button").filter((button) => button.closest("[role=group]") !== null);
    expect(buttons.map((button) => button.getBoundingClientRect().width >= 44)).toEqual([true, true, true, true]);
    expect(screen.getByRole("group", { name: "Actions of acme-box" }).getBoundingClientRect().top).toBeGreaterThan(screen.getByText("connected").getBoundingClientRect().top);
  });
});
