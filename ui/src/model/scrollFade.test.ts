import { readFileSync } from "node:fs";
import { expect, test } from "vitest";
import { FADE_BY_SCROLL, fadeFollowsScroll, moreBelow } from "./scrollFade";

test("a scroller at its top with more content than it shows has more below", () => {
  expect(moreBelow({ scrollTop: 0, clientHeight: 600, scrollHeight: 1400, paddingBottom: 0 })).toBe(true);
});

test("a scroller part way down still has more below", () => {
  expect(moreBelow({ scrollTop: 400, clientHeight: 600, scrollHeight: 1400, paddingBottom: 0 })).toBe(true);
});

test("a scroller at its end has nothing below", () => {
  expect(moreBelow({ scrollTop: 800, clientHeight: 600, scrollHeight: 1400, paddingBottom: 0 })).toBe(false);
});

test("a scroller whose content fits has nothing below", () => {
  expect(moreBelow({ scrollTop: 0, clientHeight: 600, scrollHeight: 600, paddingBottom: 0 })).toBe(false);
  expect(moreBelow({ scrollTop: 0, clientHeight: 600, scrollHeight: 300, paddingBottom: 0 })).toBe(false);
});

test("only the scroller's bottom padding left below is nothing below; padding plus content is more", () => {
  expect(moreBelow({ scrollTop: 0, clientHeight: 600, scrollHeight: 634, paddingBottom: 34 })).toBe(false);
  expect(moreBelow({ scrollTop: 766, clientHeight: 600, scrollHeight: 1400, paddingBottom: 34 })).toBe(false);
  expect(moreBelow({ scrollTop: 760, clientHeight: 600, scrollHeight: 1400, paddingBottom: 34 })).toBe(true);
});

test("a fractional scroll position short of the end by less than a pixel is the end (a zoomed field)", () => {
  expect(moreBelow({ scrollTop: 799.5, clientHeight: 600, scrollHeight: 1400, paddingBottom: 0 })).toBe(false);
  expect(moreBelow({ scrollTop: 798.5, clientHeight: 600, scrollHeight: 1400, paddingBottom: 0 })).toBe(true);
});

test("the CSS drives the fade where the browser has a named scroll timeline, its hoist to the frame and a range; else the script does", () => {
  // The one condition names all three: a browser that lacks any is the script's.
  for (const feature of ["timeline-scope:", "animation-timeline:", "animation-range:"]) {
    expect(FADE_BY_SCROLL).toContain(feature);
  }
  const asked: string[] = [];
  expect(fadeFollowsScroll((condition) => (asked.push(condition), true))).toBe(true);
  expect(fadeFollowsScroll((condition) => (asked.push(condition), false))).toBe(false);
  expect(asked, "one check each, the stylesheet's own condition").toEqual([FADE_BY_SCROLL, FADE_BY_SCROLL]);
});

test("the stylesheet's @supports for the scroll-driven fade is the hook's condition, word for word, and so is the fallback's", () => {
  const css = readFileSync(new URL("../index.css", import.meta.url), "utf8");
  expect(css).toContain(`@supports ${FADE_BY_SCROLL} {`);
  expect(css).toContain(`@supports not ${FADE_BY_SCROLL} {`);
});

test("where the CSS cannot follow the scroll, the script's flag shows the fade: the `@supports not` block sets its opacity", () => {
  // No browser test runs this block (Chromium and WebKitGTK take the scroll-driven path): its words are the proof.
  const css = readFileSync(new URL("../index.css", import.meta.url), "utf8");
  const start = css.indexOf(`@supports not ${FADE_BY_SCROLL} {`);
  const block = css.slice(start, css.indexOf(`@supports ${FADE_BY_SCROLL} {`, start));
  expect(block).toMatch(/&\[data-more-below\]\s*\{\s*opacity:\s*1;\s*\}/);
});

test("the scroll-driven fade's animation has a duration, which Firefox needs on a scroll timeline", () => {
  const css = readFileSync(new URL("../index.css", import.meta.url), "utf8");
  expect(css).toMatch(/animation: scroll-fade-out 1ms linear both;/);
});
