import { render, screen } from "@testing-library/react";
import { useState } from "react";
import { afterEach, expect, test, vi } from "vitest";
import "../../index.css";
import { Button } from "./Button";
import { atWindow, DESKTOP_WINDOW, nextFrames, PHONE_WINDOW, unmountAll } from "../test-support";
import { ScrollArea } from "./ScrollArea";

afterEach(unmountAll);

/** A column 400 px tall, as the HUD's grid row gives one, holding the right column's scroller of `rows` 100 px rows; Taller grows the twelfth to 300 px. */
function Column({ rows }: { rows: number }) {
  const [count, setCount] = useState(rows);
  const [isTall, setTall] = useState(false);
  return (
    <div style={{ display: "flex", flexDirection: "column", height: 400, width: 500 }}>
      <Button onClick={() => setCount((n) => n + 6)}>More</Button>
      <Button onClick={() => setCount(1)}>Fewer</Button>
      <Button onClick={() => setTall(true)}>Taller</Button>
      <ScrollArea place="right" data-testid="scroller">
        {Array.from({ length: count }, (_, k) => (
          <p key={k} style={{ height: isTall && k === 11 ? 300 : 100, margin: 0, flex: "none" }}>
            Row {k}
          </p>
        ))}
      </ScrollArea>
    </div>
  );
}

/** A column 400 px tall whose scroller (`place`) holds one row sized so the content overflows by `overflow` px (its padding included). */
function Sized({ place, row }: { place: "hive" | "right"; row: number }) {
  return (
    <div style={{ display: "flex", flexDirection: "column", height: 400, width: 500 }}>
      <ScrollArea place={place} data-testid="scroller">
        <p style={{ height: row, margin: 0, flex: "none" }}>Row</p>
      </ScrollArea>
    </div>
  );
}

const scroller = () => screen.getByTestId("scroller");
const fade = () => document.querySelector<HTMLElement>("[data-part=scroll-fade]")!;
/** The fade's painted opacity: what the user sees, whichever path drives it. */
const opacity = () => getComputedStyle(fade()).opacity;
/** Whether the fade shows by the script's path: its attribute. */
async function flagged(): Promise<boolean> {
  await nextFrames();
  return fade().hasAttribute("data-more-below");
}
/**
 * The fade's attribute changes since the last call (the names): on the CSS path a scroll makes none, so no
 * script and no render sits between a scroll and the fade; a size change restarts its animation by its `style`.
 */
function attributeChanges(): () => (string | null)[] {
  const records: MutationRecord[] = [];
  const watch = new MutationObserver((each) => records.push(...each));
  watch.observe(fade(), { attributes: true });
  return () => [...records.splice(0), ...watch.takeRecords()].map((record) => record.attributeName);
}
/** The fade's running animation: a restart makes a new one. */
const animation = () => fade().getAnimations()[0];

test("ScrollArea scrolls with no scrollbar: none drawn, no width taken", async () => {
  await atWindow(DESKTOP_WINDOW, async () => {
    render(<Column rows={12} />);
    await nextFrames();
    const box = scroller();
    expect(box.scrollHeight, "the content overflows").toBeGreaterThan(box.clientHeight);
    expect(getComputedStyle(box).scrollbarWidth).toBe("none");
    expect(box.offsetWidth - box.clientWidth, "no width taken by a scrollbar").toBe(0);
    expect(getComputedStyle(box).overflowY).toBe("auto");
  });
});

test("ScrollArea's bottom fade follows the scroll by CSS alone: shown while more lies below, not at the end nor when nothing overflows, no flag set", async () => {
  await atWindow(DESKTOP_WINDOW, async () => {
    render(<Column rows={12} />);
    const changes = attributeChanges();
    await expect.poll(opacity, { message: "more below at the top" }).toBe("1");
    changes();
    const before = animation();
    scroller().scrollTop = 300;
    await nextFrames();
    expect(opacity(), "more below part way").toBe("1");
    scroller().scrollTop = scroller().scrollHeight;
    await expect.poll(opacity, { message: "nothing below at the end" }).toBe("0");
    // Back up from the end: the fade comes back with the scroll, no script between.
    scroller().scrollTop = 0;
    await expect.poll(opacity, { message: "more below again at the top" }).toBe("1");
    scroller().scrollTop = scroller().scrollHeight;
    await expect.poll(opacity, { message: "nothing below at the end again" }).toBe("0");
    await nextFrames();
    expect(changes(), "a scroll changes no attribute of the fade: no script drives it").toEqual([]);
    expect(animation(), "a scroll restarts nothing").toBe(before);
    // A card grows with no scroll, no resize of the scroller and no card added: more below again.
    screen.getByRole("button", { name: "Taller" }).click();
    await expect.poll(opacity, { message: "more below once a card grew" }).toBe("1");
    scroller().scrollTop = scroller().scrollHeight;
    await expect.poll(opacity, { message: "nothing below at the new end" }).toBe("0");
    // Cards come: more below again.
    screen.getByRole("button", { name: "More" }).click();
    await expect.poll(opacity, { message: "more below once content came" }).toBe("1");
    // The content shrinks to fit: an inactive timeline leaves the fade's own opacity, none.
    screen.getByRole("button", { name: "Fewer" }).click();
    await expect.poll(opacity, { message: "nothing below when it fits" }).toBe("0");
    expect(changes(), "only the restarts' style changed, never the script's flag").not.toContain("data-more-below");
    expect(fade().hasAttribute("data-more-below")).toBe(false);
  });
});

/*
 * WebKitGTK 2.52 does not re-resolve a scroll timeline whose range shrank with no scroll (the content or
 * the frame changed): scrolled to the end, a column that comes to fit kept the fade at 0.82 to 0.99. So a
 * size change restarts the fade's animation, once a frame, by a direct write: Chromium needs none, so it can
 * only show that the restart happens, and that a scroll never makes one.
 */
test("ScrollArea restarts the fade's animation on a size change, at most once a frame, and never on a scroll", async () => {
  await atWindow(DESKTOP_WINDOW, async () => {
    render(<Column rows={12} />);
    await expect.poll(opacity, { message: "more below at the top" }).toBe("1");
    await nextFrames();
    const changes = attributeChanges();
    const atRest = animation();
    // Scrolled through and back: the same animation, no write.
    for (const top of [100, 400, scroller().scrollHeight, 0]) {
      scroller().scrollTop = top;
      await nextFrames();
    }
    expect(animation(), "a scroll restarts nothing").toBe(atRest);
    expect(changes(), "a scroll writes nothing").toEqual([]);
    // Cards leave: the scroller's content shrinks with no scroll. The fade's animation is a new one.
    screen.getByRole("button", { name: "Fewer" }).click();
    await expect.poll(() => animation() !== atRest, { message: "restarted after the content shrank" }).toBe(true);
    expect(changes().filter((name) => name === "style").length, "one restart (none then back), in one frame").toBe(2);
    expect(fade().style.animationName, "the restart leaves the stylesheet's animation").toBe("");
    expect(opacity(), "nothing below when it fits").toBe("0");
  });
});

for (const place of ["hive", "right"] as const) {
  test(`ScrollArea's ${place} shows no fade when it overflows by its own bottom padding only, and shows it once content lies below`, async () => {
    await atWindow(DESKTOP_WINDOW, async () => {
      const { rerender } = render(<Sized place={place} row={0} />);
      const style = getComputedStyle(scroller());
      const [top, bottom] = [parseFloat(style.paddingTop), parseFloat(style.paddingBottom)];
      // A row that ends at the scroller's bottom edge: only the bottom padding lies past it.
      const toTheEdge = scroller().clientHeight - top;
      rerender(<Sized place={place} row={toTheEdge + 40} />);
      await expect.poll(opacity, { message: "40 px of content below the view" }).toBe("1");
      rerender(<Sized place={place} row={toTheEdge} />);
      await expect.poll(() => scroller().scrollHeight - scroller().clientHeight, { message: "the overflow is the bottom padding" }).toBe(bottom);
      await nextFrames();
      expect(opacity(), "the padding alone is nothing below").toBe("0");
    });
  });
}

test("ScrollArea's right column leaves a card's glow room on the left and the top at wide, its content where it was", async () => {
  await atWindow(DESKTOP_WINDOW, async () => {
    render(
      <div data-testid="column" style={{ display: "flex", flexDirection: "column", height: 400, width: 500, marginLeft: 40, marginTop: 40 }}>
        <ScrollArea place="right" data-testid="scroller">
          <p data-testid="first" style={{ height: 100, margin: 0, flex: "none" }}>
            Card
          </p>
        </ScrollArea>
      </div>,
    );
    const style = getComputedStyle(scroller());
    // `card-glow` spreads 12 px (`0 0 12px 0`); an `overflow-y: auto` scroller clips its x axis too, at its padding box.
    expect([parseFloat(style.paddingLeft), parseFloat(style.paddingTop)], "room for the glow").toEqual([12, 12]);
    // The room comes out of the gap around the column, not out of the card: the card starts where the column does.
    const [column, first] = [screen.getByTestId("column").getBoundingClientRect(), screen.getByTestId("first").getBoundingClientRect()];
    expect([first.left, first.top], "the card stays where it was").toEqual([column.left, column.top]);
  });
});

test("where the browser has no scroll-driven fade, the script flags it: shown while more lies below, not at the end nor when nothing overflows", async () => {
  vi.spyOn(CSS, "supports").mockReturnValue(false);
  await atWindow(DESKTOP_WINDOW, async () => {
    render(<Column rows={12} />);
    expect(await flagged(), "more below at the top").toBe(true);
    scroller().scrollTop = 300;
    expect(await flagged(), "more below part way").toBe(true);
    scroller().scrollTop = scroller().scrollHeight;
    expect(await flagged(), "nothing below at the end").toBe(false);
    // A card grows with no scroll, no resize of the scroller and no card added: more below again.
    screen.getByRole("button", { name: "Taller" }).click();
    expect(await flagged(), "more below once a card grew").toBe(true);
    scroller().scrollTop = scroller().scrollHeight;
    expect(await flagged(), "nothing below at the new end").toBe(false);
    // Cards come: more below again.
    screen.getByRole("button", { name: "More" }).click();
    expect(await flagged(), "more below once content came").toBe(true);
    // The content shrinks to fit: nothing below.
    screen.getByRole("button", { name: "Fewer" }).click();
    expect(await flagged(), "nothing below when it fits").toBe(false);
  });
});

test("the script's fade is right at mount, before any observer reports", async () => {
  vi.spyOn(CSS, "supports").mockReturnValue(false);
  await atWindow(DESKTOP_WINDOW, () => {
    render(<Column rows={12} />);
    expect(fade().hasAttribute("data-more-below"), "measured in the mount's layout effect").toBe(true);
  });
});

test("ScrollArea's fade is an overlay over the scroller's bottom edge in the page's colour, taking no pointer", async () => {
  await atWindow(DESKTOP_WINDOW, async () => {
    render(<Column rows={12} />);
    await nextFrames();
    const box = scroller().getBoundingClientRect();
    const overlay = fade().getBoundingClientRect();
    const style = getComputedStyle(fade());
    expect([overlay.left, overlay.right, overlay.bottom], "across the scroller's bottom edge").toEqual([box.left, box.right, box.bottom]);
    // Never taller than the scroller's `scroll-pb-5`, so a card brought into view is never under it.
    expect(overlay.height).toBe(20);
    expect(style.pointerEvents).toBe("none");
    expect(style.position).toBe("absolute");
    // Over a hovered or held hex cell (`z-index: 2`), under a tooltip (`z-50`).
    expect(Number(style.zIndex)).toBeGreaterThan(2);
    expect(Number(style.zIndex)).toBeLessThan(50);
    // The page's colour at the bottom, fading to nothing at the top.
    const probe = document.createElement("span");
    probe.style.color = "var(--color-surface-page)";
    document.body.append(probe);
    const page = getComputedStyle(probe).color;
    probe.remove();
    expect(style.backgroundImage).toMatch(/^linear-gradient\(to top/);
    expect(style.backgroundImage).toContain(page);
    // The scroller's content is not the fade's: a card count reads only the scroller's children.
    expect([...scroller().children].some((child) => child === fade())).toBe(false);
  });
});

test("ScrollArea shows no fade on the phone, where the page scrolls", async () => {
  await atWindow(PHONE_WINDOW, async () => {
    render(<Column rows={12} />);
    await nextFrames();
    expect(getComputedStyle(fade()).display).toBe("none");
    expect(getComputedStyle(scroller()).overflowY, "the page scrolls, not the column").toBe("visible");
  });
});
