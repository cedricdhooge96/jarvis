import { fireEvent, render, screen, within } from "@testing-library/react";
import { useRef, useState } from "react";
import { page, userEvent } from "vitest/browser";
import { afterEach, expect, test } from "vitest";
import "../../index.css";
import { atWindow, DESKTOP_WINDOW, PHONE_WINDOW, unmountAll } from "../test-support";
import { Button } from "./Button";
import { Dialog } from "./Dialog";

afterEach(unmountAll);

function Harness({ onSubmit, onClose, tall = false }: { onSubmit?: () => void; onClose?: () => void; tall?: boolean }) {
  const [open, setOpen] = useState(false);
  const opener = useRef<HTMLButtonElement>(null);
  const close = () => {
    onClose?.();
    setOpen(false);
  };
  return (
    <>
      <Button ref={opener} onClick={() => setOpen(true)}>
        Open
      </Button>
      <Button data-testid="behind">Behind</Button>
      <Dialog open={open} onClose={close} returnFocus={opener} data-part="demo-dialog">
        <Dialog.Form
          data-action="demo"
          onSubmit={(event) => {
            event.preventDefault();
            onSubmit?.();
            setOpen(false);
          }}
        >
          <Dialog.Title>Settings</Dialog.Title>
          <Dialog.Note id="demo-note">Jarvis applies this on Apply.</Dialog.Note>
          {/* Taller than any viewport, so the dialog scrolls. */}
          {tall ? <div data-part="demo-tall" style={{ height: 4000 }} /> : null}
          <Dialog.Error data-part="demo-error">{null}</Dialog.Error>
          <Dialog.Actions>
            <Button onClick={close}>Cancel</Button>
            <Button variant="primary" type="submit">
              Save
            </Button>
          </Dialog.Actions>
        </Dialog.Form>
      </Dialog>
    </>
  );
}

const dialogOf = () => document.querySelector<HTMLDialogElement>("[data-part=demo-dialog]")!;

test("Dialog opens modal, Escape closes it, and focus returns to the opener", async () => {
  render(<Harness />);
  // Closed, the dialog is in the page but not rendered.
  expect(dialogOf().open).toBe(false);

  await userEvent.click(screen.getByRole("button", { name: "Open" }));
  const dialog = screen.getByRole("dialog", { name: "Settings" }) as HTMLDialogElement;
  expect(dialog).toBe(dialogOf());
  // Modal: the top layer, so the rest of the page is inert and the dialog traps the focus.
  expect(dialog.matches(":modal")).toBe(true);
  expect(dialog.contains(document.activeElement)).toBe(true);
  // `.dialog`: 460px wide at most (less on a phone) on a panel with a line border, over the scrim.
  const look = getComputedStyle(dialog);
  expect(Number.parseFloat(look.width)).toBeLessThanOrEqual(460);
  expect([look.paddingTop, look.borderTopColor, look.backgroundColor]).toEqual([
    "20px",
    "rgb(30, 58, 82)",
    "rgb(11, 22, 34)",
  ]);
  expect(getComputedStyle(dialog, "::backdrop").backgroundColor).toBe("rgba(5, 9, 15, 0.72)");
  // The title is an h2; the error is hidden while empty and announced once it says something.
  expect(screen.getByRole("heading", { name: "Settings" }).localName).toBe("h2");
  const error = document.querySelector<HTMLElement>("[data-part=demo-error]")!;
  expect([error.getAttribute("role"), error.hidden]).toEqual(["alert", true]);

  await userEvent.keyboard("{Escape}");
  expect(dialog.open).toBe(false);
  expect(document.activeElement).toBe(screen.getByRole("button", { name: "Open" }));

  // Open again: a close by the caller (Cancel) returns the focus too.
  await userEvent.click(screen.getByRole("button", { name: "Open" }));
  expect(dialog.open).toBe(true);
  await userEvent.click(screen.getByRole("button", { name: "Cancel" }));
  expect(dialog.open).toBe(false);
  expect(document.activeElement).toBe(screen.getByRole("button", { name: "Open" }));
});

test("Dialog opens at its top each time, wherever it was scrolled when it closed", async () => {
  render(<Harness tall />);
  await userEvent.click(screen.getByRole("button", { name: "Open" }));
  const dialog = dialogOf();
  expect(dialog.scrollHeight).toBeGreaterThan(dialog.clientHeight);
  // Scrolled to its Cancel, as a click on Cancel scrolls it, then closed by it.
  dialog.scrollTop = dialog.scrollHeight;
  expect(dialog.scrollTop).toBeGreaterThan(0);
  await userEvent.click(screen.getByRole("button", { name: "Cancel" }));
  expect(dialog.open).toBe(false);

  await userEvent.click(screen.getByRole("button", { name: "Open" }));
  expect(dialog.open).toBe(true);
  expect(dialog.scrollTop).toBe(0);
});

test("Dialog closes on its form's submit, and its error shows what it is given", async () => {
  let submitted = 0;
  render(<Harness onSubmit={() => (submitted += 1)} />);
  await userEvent.click(screen.getByRole("button", { name: "Open" }));

  await userEvent.click(screen.getByRole("button", { name: "Save" }));

  expect(submitted).toBe(1);
  expect(dialogOf().open).toBe(false);
  expect(document.activeElement).toBe(screen.getByRole("button", { name: "Open" }));

  const { rerender } = render(
    <Dialog open={false} onClose={() => {}} returnFocus={{ current: null }}>
      <Dialog.Title>Settings</Dialog.Title>
      <Dialog.Error data-part="error-2">{null}</Dialog.Error>
    </Dialog>,
  );
  expect(document.querySelector<HTMLElement>("[data-part=error-2]")!.hidden).toBe(true);
  rerender(
    <Dialog open={false} onClose={() => {}} returnFocus={{ current: null }}>
      <Dialog.Title>Settings</Dialog.Title>
      <Dialog.Error data-part="error-2">Enter a whole number from 1 to 4.</Dialog.Error>
    </Dialog>,
  );
  const error = document.querySelector<HTMLElement>("[data-part=error-2]")!;
  expect([error.hidden, error.textContent]).toEqual([false, "Enter a whole number from 1 to 4."]);
});

/**
 * Opens the dialog the way a mouse does on macOS WebKit: the click does not focus the opener, so
 * the focus stays on "Behind". Chromium's own close steps give the focus back to "Behind"; only
 * `returnFocus` takes it to the opener.
 */
function openWithFocusElsewhere() {
  screen.getByTestId("behind").focus();
  fireEvent.click(screen.getByRole("button", { name: "Open" }));
  expect(dialogOf().open).toBe(true);
}

test("Dialog returns the focus to the opener, not to what held it before, after Escape, Cancel and a submit", async () => {
  render(<Harness />);
  const opener = screen.getByRole("button", { name: "Open" });

  openWithFocusElsewhere();
  await userEvent.keyboard("{Escape}");
  expect([dialogOf().open, document.activeElement]).toEqual([false, opener]);

  openWithFocusElsewhere();
  await userEvent.click(screen.getByRole("button", { name: "Cancel" }));
  expect([dialogOf().open, document.activeElement]).toEqual([false, opener]);

  openWithFocusElsewhere();
  await userEvent.click(screen.getByRole("button", { name: "Save" }));
  expect([dialogOf().open, document.activeElement]).toEqual([false, opener]);
});

test("Dialog gives the focus back at the close itself, not a task later: Chromium's own close steps first give it to what held it before", () => {
  render(<Harness />);
  const opener = screen.getByRole("button", { name: "Open" });
  const form = () => dialogOf().querySelector("form")!;

  // Each close is read in the same task: the `close` event, which comes later, must not be what moves the focus.
  // The caller's closes first (Cancel, a submit): they fail on timing alone, so no earlier step masks them.
  openWithFocusElsewhere();
  fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
  expect([dialogOf().open, document.activeElement]).toEqual([false, opener]);

  openWithFocusElsewhere();
  fireEvent.submit(form());
  expect([dialogOf().open, document.activeElement]).toEqual([false, opener]);

  openWithFocusElsewhere();
  fireEvent.keyDown(document.activeElement!, { key: "Escape" });
  expect([dialogOf().open, document.activeElement]).toEqual([false, opener]);
});

test("Dialog calls onClose once per close: once for Escape, once for a Cancel that closes through it", async () => {
  let closes = 0;
  render(<Harness onClose={() => (closes += 1)} />);

  await userEvent.click(screen.getByRole("button", { name: "Open" }));
  await userEvent.keyboard("{Escape}");
  expect(closes).toBe(1);

  await userEvent.click(screen.getByRole("button", { name: "Open" }));
  await userEvent.click(screen.getByRole("button", { name: "Cancel" }));
  expect(closes).toBe(2);

  // A close the caller makes by itself (the sent form sets `open` false) is not reported back.
  await userEvent.click(screen.getByRole("button", { name: "Open" }));
  await userEvent.click(screen.getByRole("button", { name: "Save" }));
  expect([dialogOf().open, closes]).toEqual([false, 2]);
});

test("Dialog without a Dialog.Title throws, and so does a Dialog part outside a Dialog", () => {
  expect(() =>
    render(
      <Dialog open={false} onClose={() => {}} returnFocus={{ current: null }}>
        <Dialog.Form>
          <Dialog.Note>Jarvis applies this on Apply.</Dialog.Note>
        </Dialog.Form>
      </Dialog>,
    ),
  ).toThrow("A Dialog is named by its Dialog.Title");
  expect(() => render(<Dialog.Title>Settings</Dialog.Title>)).toThrow("Dialog.Title is used outside a Dialog");
});

test("Dialog.Body lays out a dialog with no form as Dialog.Form does, so it can open inside another dialog's form", async () => {
  function Nested() {
    const [open, setOpen] = useState(false);
    const opener = useRef<HTMLButtonElement>(null);
    return (
      <Dialog open onClose={() => {}} returnFocus={{ current: null }}>
        <Dialog.Form data-part="outer-form">
          <Dialog.Title>Settings</Dialog.Title>
          <Button ref={opener} onClick={() => setOpen(true)}>
            Ask
          </Button>
          <Dialog open={open} onClose={() => setOpen(false)} returnFocus={opener} data-part="inner-dialog">
            <Dialog.Body data-part="inner-body">
              <Dialog.Title>Sure?</Dialog.Title>
            </Dialog.Body>
          </Dialog>
        </Dialog.Form>
      </Dialog>
    );
  }
  render(<Nested />);
  await userEvent.click(screen.getByRole("button", { name: "Ask" }));

  const body = document.querySelector<HTMLElement>("[data-part=inner-body]")!;
  expect(body.localName).toBe("div");
  expect(body.closest("form")).toBe(document.querySelector("[data-part=outer-form]"));
  expect(body.querySelector("form")).toBeNull();
  const look = getComputedStyle(body);
  expect([look.display, look.flexDirection, look.rowGap]).toEqual(["flex", "column", "10px"]);
  expect(screen.getByRole("dialog", { name: "Sure?" }).matches(":modal")).toBe(true);
});

test("the wide size gives a dialog 640px, and each size keeps its gutter on a phone", async () => {
  const returnFocus = { current: null };
  render(
    <>
      <Dialog open onClose={() => {}} returnFocus={returnFocus}>
        <Dialog.Title>Regular</Dialog.Title>
      </Dialog>
      <Dialog open onClose={() => {}} returnFocus={returnFocus} size="wide">
        <Dialog.Title>Wide</Dialog.Title>
      </Dialog>
    </>,
  );
  const regular = screen.getByRole("dialog", { name: "Regular" });
  const wide = screen.getByRole("dialog", { name: "Wide" });
  const size = [window.innerWidth, window.innerHeight] as const;
  try {
    await page.viewport(1440, 900);
    expect([regular.offsetWidth, wide.offsetWidth]).toEqual([460, 640]);
    await page.viewport(390, 844);
    expect(wide.offsetWidth).toBe(regular.offsetWidth);
    expect(wide.offsetWidth).toBeLessThanOrEqual(window.innerWidth - 32);
  } finally {
    await page.viewport(...size);
  }
});

test("a page opens with its title focused, so on the phone no field raises the keyboard over it; another dialog with its first control", () => {
  const returnFocus = { current: null };
  const { rerender } = render(
    <Dialog open onClose={() => {}} returnFocus={returnFocus} size="page">
      <Dialog.Title>Settings</Dialog.Title>
      <input aria-label="Agents" />
    </Dialog>,
  );
  expect(document.activeElement).toBe(screen.getByRole("heading", { name: "Settings" }));

  rerender(<></>);
  render(
    <Dialog open onClose={() => {}} returnFocus={returnFocus}>
      <Dialog.Title>Add</Dialog.Title>
      <input aria-label="Text" />
    </Dialog>,
  );
  expect(document.activeElement).toBe(screen.getByRole("textbox", { name: "Text" }));
});

test("Dialog.Section is a section named by its caption", () => {
  render(
    <Dialog.Section title="Hosts" data-part="hosts">
      <p>This PC</p>
    </Dialog.Section>,
  );
  const section = screen.getByRole("region", { name: "Hosts" });
  expect([section.localName, section.dataset["part"], section.textContent]).toEqual(["section", "hosts", "HostsThis PC"]);
});

test("a page Dialog.Section heads its content with its heading, its lead, and a read-only tag and line, before anything else", () => {
  render(
    <Dialog.Section look="page" title="Hosts" lead="Where clones live." readOnly={{ tag: "Read only · changed at the desktop", line: "Hosts are changed there." }} data-part="hosts">
      <p>This PC</p>
    </Dialog.Section>,
  );
  const section = screen.getByRole("region", { name: "Hosts" });
  const [head, content] = [...section.children];
  expect(within(head as HTMLElement).getByRole("heading", { name: "Hosts", level: 3 })).toBeTruthy();
  expect(head?.querySelector("[data-part=lead]")?.textContent).toBe("Where clones live.");
  expect(head?.querySelector("[data-part=read-only-tag]")?.textContent).toBe("Read only · changed at the desktop");
  expect(head?.querySelector("[data-part=read-only-tag] svg")).not.toBeNull();
  expect(head?.querySelector("[data-part=read-only]")?.textContent).toBe("Hosts are changed there.");
  expect(content?.textContent).toBe("This PC");
});

test("a page Dialog.Section's heading is hidden below the breakpoint unless shown always, and it has no tag when not read-only", async () => {
  render(
    <>
      <Dialog.Section look="page" title="Limits">
        <p>agents</p>
      </Dialog.Section>
      <Dialog.Section look="page" title="3 settings match" titleShown="always">
        <p>results</p>
      </Dialog.Section>
    </>,
  );
  const width = (name: string) => screen.getByRole("heading", { name }).getBoundingClientRect().width;
  await atWindow(PHONE_WINDOW, () => expect([width("Limits") <= 1, width("3 settings match") > 1]).toEqual([true, true]));
  await atWindow(DESKTOP_WINDOW, () => expect(width("Limits")).toBeGreaterThan(1));
  expect(document.querySelector("[data-part=read-only-tag]")).toBeNull();
});

/** A `page` dialog: its head, a rail, a main taller than any window, and a foot. */
function PageDialog({ open = true, onClose = () => {} }: { open?: boolean; onClose?: () => void }) {
  return (
    <Dialog open={open} onClose={onClose} returnFocus={{ current: null }} size="page" data-part="page-dialog">
      <Dialog.Head data-part="page-head">
        <Dialog.Title>Settings</Dialog.Title>
        <Button>Close</Button>
      </Dialog.Head>
      <Dialog.Nav aria-label="Sections" data-part="page-nav">
        <Button>Limits</Button>
      </Dialog.Nav>
      <Dialog.Main data-part="page-main">
        <input aria-label="Agents" />
        <p data-part="page-prose">{"Running text that would run the whole width of the window. ".repeat(40)}</p>
        <div style={{ height: 4000 }} />
      </Dialog.Main>
      <Dialog.Foot data-part="page-foot">
        <Button>Apply</Button>
      </Dialog.Foot>
    </Dialog>
  );
}

const part = (name: string) => document.querySelector<HTMLElement>(`[data-part=${name}]`)!;

test("a page dialog fills the window at the wide breakpoint, with no border: the head on top, the rail beside the main, the foot under the main, and only the main scrolls", async () => {
  const size = [window.innerWidth, window.innerHeight] as const;
  try {
    await page.viewport(1440, 900);
    render(<PageDialog />);
    const dialog = screen.getByRole("dialog", { name: "Settings" });
    // The whole window (the user's look: Settings full screen), as the phone's column is.
    const box = dialog.getBoundingClientRect();
    expect([box.width, box.height, box.left, box.top]).toEqual([1440, 900, 0, 0]);
    const [head, nav, main, foot] = ["page-head", "page-nav", "page-main", "page-foot"].map((name) => part(name).getBoundingClientRect());
    expect(head!.width).toBe(1440);
    expect(nav!.top).toBe(head!.bottom);
    expect(nav!.right).toBeLessThanOrEqual(main!.left);
    expect(nav!.bottom).toBe(900);
    expect([foot!.left, foot!.right, foot!.top, foot!.bottom]).toEqual([main!.left, 1440, main!.bottom, 900]);
    expect(document.documentElement.scrollWidth).toBeLessThanOrEqual(1440);
    expect(screen.getByRole("navigation", { name: "Sections" }).localName).toBe("nav");
    // The main is the one scroller: the dialog itself does not scroll.
    const mainElement = part("page-main");
    expect(mainElement.localName).toBe("main");
    expect(mainElement.scrollHeight).toBeGreaterThan(mainElement.clientHeight);
    expect(getComputedStyle(mainElement).overflowY).toBe("auto");
    expect(dialog.scrollHeight).toBe(dialog.clientHeight);
  } finally {
    await page.viewport(...size);
  }
});

test("on a very wide window, up to ultra-wide, the main's content takes the whole width beside the rail, and running text keeps a readable measure (issue #60)", async () => {
  const size = [window.innerWidth, window.innerHeight] as const;
  try {
    for (const [width, height] of [
      [1440, 900],
      [2560, 1440],
      [3440, 1440],
    ] as const) {
      await page.viewport(width, height);
      render(<PageDialog />);
      const main = part("page-main").getBoundingClientRect();
      const content = part("page-main").lastElementChild!.getBoundingClientRect();
      const prose = part("page-prose");
      const measure = Number.parseFloat(getComputedStyle(prose).maxWidth);
      const em = Number.parseFloat(getComputedStyle(prose).fontSize);

      expect({ width, dialog: screen.getByRole("dialog", { name: "Settings" }).getBoundingClientRect().width, content: content.width, left: content.left - main.left }).toEqual({
        width,
        dialog: width,
        content: main.width - 40,
        left: 20,
      });
      // About 75 characters at most: no paragraph runs the width of an ultra-wide window.
      expect(prose.getBoundingClientRect().width, `${width}`).toBeCloseTo(measure, 1);
      expect(measure / em, `${width}`).toBeLessThanOrEqual(48);
      unmountAll();
    }
  } finally {
    await page.viewport(...size);
  }
});

test("below the wide breakpoint a page dialog is a column the whole window: the phone screen, the main scrolling and the foot pinned at the bottom", async () => {
  const size = [window.innerWidth, window.innerHeight] as const;
  try {
    await page.viewport(390, 844);
    render(<PageDialog />);
    const dialog = screen.getByRole("dialog", { name: "Settings" });
    const box = dialog.getBoundingClientRect();
    expect([box.left, box.top, box.width, box.height]).toEqual([0, 0, 390, 844]);
    const main = part("page-main");
    expect(main.scrollHeight).toBeGreaterThan(main.clientHeight);
    main.scrollTop = 1000;
    const foot = part("page-foot").getBoundingClientRect();
    expect(foot.bottom).toBe(844);
    expect(foot.top).toBeGreaterThan(700);
    expect(dialog.scrollHeight).toBe(dialog.clientHeight);
    expect(document.documentElement.scrollWidth).toBeLessThanOrEqual(390);
    // A narrow desktop window: the whole window too, not a 460px column.
    await page.viewport(1100, 800);
    expect([dialog.getBoundingClientRect().left, dialog.getBoundingClientRect().top, dialog.offsetWidth, dialog.offsetHeight]).toEqual([0, 0, 1100, 800]);
  } finally {
    await page.viewport(...size);
  }
});

test("on the phone a page dialog's head stays put when a low field is scrolled into view or focused: only the main scrolls (N1)", async () => {
  const size = [window.innerWidth, window.innerHeight] as const;
  try {
    await page.viewport(390, 844);
    render(
      <Dialog open onClose={() => {}} returnFocus={{ current: null }} size="page" data-part="page-dialog">
        <Dialog.Head data-part="page-head">
          <Dialog.Title>Settings</Dialog.Title>
          <Button>Close</Button>
        </Dialog.Head>
        <Dialog.Main data-part="page-main">
          <div style={{ height: 1200 }} />
          {/* A visually hidden label (absolute, as `sr-only` is) far down the main: its box must not make the page scroll. */}
          <span className="sr-only">a label read by a screen reader</span>
          <input aria-label="Low" data-part="low-field" />
          <div style={{ height: 40 }} />
        </Dialog.Main>
      </Dialog>,
    );
    const dialog = screen.getByRole("dialog", { name: "Settings" });
    const field = part("low-field");
    field.scrollIntoView({ block: "start" });
    const scrolled = { head: part("page-head").getBoundingClientRect().top, dialog: dialog.scrollTop, main: part("page-main").scrollTop > 0 };
    field.focus();

    expect(scrolled).toEqual({ head: 0, dialog: 0, main: true });
    expect([part("page-head").getBoundingClientRect().top, dialog.scrollTop]).toEqual([0, 0]);
  } finally {
    await page.viewport(...size);
  }
});

test("a closed page dialog is not shown: its layout waits for it to open", () => {
  render(<PageDialog open={false} />);
  expect(getComputedStyle(part("page-dialog")).display).toBe("none");
});

test("a page dialog opens with its title focused and its main at the top, wherever it was scrolled when it closed", async () => {
  function Reopen() {
    const [open, setOpen] = useState(true);
    return (
      <>
        <Button onClick={() => setOpen(true)}>Open</Button>
        <PageDialog open={open} onClose={() => setOpen(false)} />
      </>
    );
  }
  render(<Reopen />);
  expect(document.activeElement).toBe(screen.getByRole("heading", { name: "Settings" }));
  part("page-main").scrollTop = 900;
  expect(part("page-main").scrollTop).toBeGreaterThan(0);
  await userEvent.keyboard("{Escape}");
  expect((part("page-dialog") as HTMLDialogElement).open).toBe(false);
  await userEvent.click(screen.getByRole("button", { name: "Open" }));
  expect((part("page-dialog") as HTMLDialogElement).open).toBe(true);
  expect(part("page-main").scrollTop).toBe(0);
  expect(document.activeElement).toBe(screen.getByRole("heading", { name: "Settings" }));
});

test("Dialog.Actions with a lead: the lead at the row's start, the buttons at its end; on a phone the lead has a row of its own", async () => {
  render(
    <Dialog open onClose={() => {}} returnFocus={{ current: null }} size="wide">
      <Dialog.Title>Add work</Dialog.Title>
      <Dialog.Actions lead={<Button>Start after rating</Button>}>
        <Button>Cancel</Button>
        <Button variant="primary">Add 2</Button>
      </Dialog.Actions>
    </Dialog>,
  );
  const box = (name: string) => screen.getByRole("button", { name }).getBoundingClientRect();
  await atWindow(DESKTOP_WINDOW, () => {
    expect(box("Start after rating").right).toBeLessThan(box("Cancel").left);
    expect(Math.round(box("Start after rating").top)).toBe(Math.round(box("Cancel").top));
    expect(box("Add 2").left).toBeGreaterThan(box("Cancel").right);
  });
  await atWindow(PHONE_WINDOW, () => {
    expect(box("Add 2").top).toBeGreaterThanOrEqual(box("Start after rating").bottom);
    expect(Math.round(box("Add 2").top)).toBe(Math.round(box("Cancel").top));
  });
});

test("Dialog.Title tone accent is cyan capitals; onClose puts a ✕ named Close at the title line's end, which closes", async () => {
  const closes: string[] = [];
  render(
    <Dialog open onClose={() => {}} returnFocus={{ current: null }}>
      <Dialog.Title tone="accent" onClose={() => closes.push("close")}>
        Add work
      </Dialog.Title>
    </Dialog>,
  );
  const title = screen.getByRole("heading", { name: "Add work" });
  expect([getComputedStyle(title).color, getComputedStyle(title).textTransform]).toEqual(["rgb(79, 216, 255)", "uppercase"]);
  const close = screen.getByRole("button", { name: "Close" });
  expect(close.getBoundingClientRect().left).toBeGreaterThan(title.getBoundingClientRect().right);
  await userEvent.click(close);
  expect(closes).toEqual(["close"]);
});

test("Dialog.Status says what Jarvis read: a green caption and plain words, the danger colour when refused; a polite status, never an alert", () => {
  render(
    <Dialog open onClose={() => {}} returnFocus={{ current: null }}>
      <Dialog.Title>New batch</Dialog.Title>
      <Dialog.Status tone="read" caption="Understood" data-part="read">
        epic #40 · 9 sub-issues in acme/demo
      </Dialog.Status>
      <Dialog.Status tone="refused" data-part="refused">
        Not a source: make it faster.
      </Dialog.Status>
      <Dialog.Status tone="reading" data-part="empty" />
    </Dialog>,
  );
  const [read, refused, empty] = ["read", "refused", "empty"].map((name) => document.querySelector<HTMLElement>(`[data-part=${name}]`)!);
  expect([read!.getAttribute("role"), read!.getAttribute("aria-live"), read!.textContent]).toEqual(["status", "polite", "Understoodepic #40 · 9 sub-issues in acme/demo"]);
  expect(getComputedStyle(within(read!).getByText("Understood")).color).toBe("rgb(91, 227, 154)");
  expect(getComputedStyle(within(read!).getByText("epic #40 · 9 sub-issues in acme/demo")).color).toBe("rgb(220, 234, 245)");
  expect(getComputedStyle(refused!).color).toBe("rgb(255, 90, 102)");
  // Saying nothing, it keeps its line, so the dialog does not jump as the user types.
  expect([empty!.textContent, empty!.getBoundingClientRect().height]).toEqual(["", 20]);
});

test("the card size holds one card wide over the main area: 1040px at most, 48px clear of each edge, no frame of its own", async () => {
  const returnFocus = { current: null };
  render(
    <Dialog open onClose={() => {}} returnFocus={returnFocus} size="card" labelledBy="card-title">
      <h2 id="card-title">A card</h2>
    </Dialog>,
  );
  const card = screen.getByRole("dialog", { name: "A card" });
  const size = [window.innerWidth, window.innerHeight] as const;
  try {
    await page.viewport(1440, 900);
    expect(card.offsetWidth).toBe(1040);
    await page.viewport(1280, 800);
    expect(card.offsetWidth).toBe(1040);
    await page.viewport(1100, 800);
    expect(card.offsetWidth).toBe(1100 - 96);
    const look = getComputedStyle(card);
    expect([look.borderTopWidth, look.paddingTop, look.backgroundColor]).toEqual(["0px", "0px", "rgba(0, 0, 0, 0)"]);
  } finally {
    await page.viewport(...size);
  }
});

test("a dialog named by a heading of its own holds no Dialog.Title: one heading names it, its ✕ at the line's end", async () => {
  const returnFocus = { current: null };
  const closes: number[] = [];
  render(
    <Dialog open onClose={() => {}} returnFocus={returnFocus} size="card" labelledBy="own-heading">
      <Dialog.Close onClose={() => closes.push(1)} />
      <h2 id="own-heading">A card</h2>
    </Dialog>,
  );
  const dialog = screen.getByRole("dialog", { name: "A card" });
  expect(screen.getAllByRole("heading")).toHaveLength(1);
  const close = screen.getByRole("button", { name: "Close" });
  expect(Math.round(close.getBoundingClientRect().right)).toBe(Math.round(dialog.getBoundingClientRect().right));
  close.click();
  expect(closes).toEqual([1]);
});

test("a sheet sits at the window's foot, its full width, under the accent's edge, and scrolls inside itself", async () => {
  function Sheet() {
    const opener = useRef<HTMLButtonElement>(null);
    return (
      <>
        <Button ref={opener}>Open</Button>
        <Dialog open size="sheet" onClose={() => {}} returnFocus={opener} data-part="demo-sheet">
          <Dialog.Title>Step 9 Review</Dialog.Title>
          <div style={{ height: 4000 }} />
        </Dialog>
      </>
    );
  }
  await atWindow(PHONE_WINDOW, async () => {
    render(<Sheet />);
    const sheet = document.querySelector<HTMLDialogElement>("[data-part=demo-sheet]")!;
    const box = sheet.getBoundingClientRect();
    expect([sheet.open, Math.round(box.width), Math.round(box.bottom)]).toEqual([true, PHONE_WINDOW[0], PHONE_WINDOW[1]]);
    expect(box.height).toBeLessThanOrEqual(PHONE_WINDOW[1] * 0.85 + 1);
    expect(getComputedStyle(sheet).overflowY).toBe("auto");
    expect(within(sheet).getByRole("heading", { name: "Step 9 Review" })).toBeTruthy();
  });
});

// Issue #6: a page section's help is the ? at its lead's end; issue #61: its words show in a popover, nothing moves.
test("a page Dialog.Section with help puts Help: <title> after its lead, and its words in a popover once pressed", async () => {
  render(
    <Dialog.Section look="page" title="Repositories" lead="What Jarvis may do." help="Each repository Jarvis works in.">
      <p>acme/demo</p>
    </Dialog.Section>,
  );
  const section = screen.getByRole("region", { name: "Repositories" });
  const head = section.querySelector<HTMLElement>("[data-part=section-head]")!;
  const toggle = within(head).getByRole("button", { name: "Help: Repositories" });
  const text = head.querySelector<HTMLElement>("[data-part=help]")!;
  expect(text.checkVisibility()).toBe(false);
  const height = head.getBoundingClientRect().height;

  await userEvent.click(toggle);
  expect([text.matches(":popover-open"), text.textContent]).toEqual([true, "Each repository Jarvis works in."]);
  expect(text.getBoundingClientRect().top).toBeGreaterThanOrEqual(toggle.getBoundingClientRect().bottom);
  // Over the page: the head keeps its height.
  expect(head.getBoundingClientRect().height).toBe(height);
});

// A lead that wraps on a phone puts its ? at the section's right edge: the ?'s 44px hit area stays inside the section, so
// nothing sticks out of it (Limits and usage, boards 5.16 and 6.6 at 390 × 844).
test("on a phone the ? at the end of a page Dialog.Section's long lead keeps its hit area inside the section", async () => {
  await atWindow(PHONE_WINDOW, () => {
    render(
      <Dialog.Section
        look="page"
        title="Limits and usage"
        lead="How many agents run at once on each machine, how much of the plan is used, and what holds work now. A change waits for Apply."
        help="Each machine runs its own agents."
      >
        <p>acme/demo</p>
      </Dialog.Section>,
    );
    const section = screen.getByRole("region", { name: "Limits and usage" });
    const toggle = within(section).getByRole("button", { name: "Help: Limits and usage" });
    const edge = section.getBoundingClientRect().right;
    expect(toggle.getBoundingClientRect().width, "a 44px target").toBe(44);
    expect(toggle.getBoundingClientRect().right, "the ? at the end of the lead's line").toBeGreaterThan(edge - 44);
    const out = [...section.querySelectorAll("*")].filter((child) => child.getBoundingClientRect().right > edge + 0.5);
    expect(
      out.map((child) => child.getAttribute("aria-label") ?? child.tagName),
      "nothing sticks out of the section",
    ).toEqual([]);
  });
});
