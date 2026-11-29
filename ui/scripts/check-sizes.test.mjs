// The size check (`check-sizes.mjs`, item 13): an arbitrary text size, tracking, leading or spacing
// utility fails; Tailwind's named steps, the allowed keywords and fluid fits, and geometry pass.
//
//   node --test scripts/check-sizes.test.mjs
import { test } from "node:test";
import assert from "node:assert/strict";
import { fileURLToPath } from "node:url";
import { check, offScale } from "./check-sizes.mjs";

test("an arbitrary text size, tracking, leading, line-height or spacing fails, with its variants", () => {
  assert.deepEqual(offScale(`const a = "font-mono text-[13px] tracking-[0.12em] uppercase";`), ["text-[13px]", "tracking-[0.12em]"]);
  assert.deepEqual(offScale(`base: "max-wide:text-[15px] leading-[1.45]",`), ["max-wide:text-[15px]", "leading-[1.45]"]);
  assert.deepEqual(offScale("`gap-x-[18px] py-[3px] mr-[-10px] -mt-[2px] ${FOCUS_RING}`"), ["gap-x-[18px]", "py-[3px]", "mr-[-10px]", "-mt-[2px]"]);
  assert.deepEqual(offScale(`<span className="text-sm/[20px] space-y-[5px] p-[1rem]">`), ["text-sm/[20px]", "space-y-[5px]", "p-[1rem]"]);
  assert.deepEqual(offScale(`"text-[0.8rem] text-[calc(1em+2px)]"`), ["text-[0.8rem]", "text-[calc(1em+2px)]"]);
});

test("every variant and important spelling fails too, one line each", () => {
  assert.deepEqual(offScale(`"data-[state=open]:text-[13px]"`), ["data-[state=open]:text-[13px]"]);
  assert.deepEqual(offScale(`"*:p-[3px]"`), ["*:p-[3px]"]);
  assert.deepEqual(offScale(`"[&>svg]:mr-[5px]"`), ["[&>svg]:mr-[5px]"]);
  assert.deepEqual(offScale(`"aria-[current=step]:tracking-[0.2em]"`), ["aria-[current=step]:tracking-[0.2em]"]);
  assert.deepEqual(offScale(`"p-[3px]!"`), ["p-[3px]!"]);
  assert.deepEqual(offScale(`"!p-[3px]"`), ["!p-[3px]"]);
  assert.deepEqual(offScale(`"text-[length:13px]"`), ["text-[length:13px]"]);
  assert.deepEqual(offScale(`"group-hover/fold:max-wide:leading-[1.1]"`), ["group-hover/fold:max-wide:leading-[1.1]"]);
});

test("an arbitrary size with a line-height modifier fails, one line each", () => {
  assert.deepEqual(offScale(`"text-[13px]/5"`), ["text-[13px]/5"]);
  assert.deepEqual(offScale(`"text-[13px]/[18px]"`), ["text-[13px]/[18px]"]);
});

test("an arbitrary property that sets a size fails, one line each", () => {
  assert.deepEqual(offScale(`"[font-size:13px]"`), ["[font-size:13px]"]);
  assert.deepEqual(offScale(`"[letter-spacing:0.12em]"`), ["[letter-spacing:0.12em]"]);
  assert.deepEqual(offScale(`"[line-height:1.45]"`), ["[line-height:1.45]"]);
  assert.deepEqual(offScale(`"[padding:3px]"`), ["[padding:3px]"]);
  assert.deepEqual(offScale(`"[margin:3px]"`), ["[margin:3px]"]);
  assert.deepEqual(offScale(`"[gap:18px]"`), ["[gap:18px]"]);
});

test("a class behind a variant whose brackets hold a quote fails whole, one line each", () => {
  assert.deepEqual(offScale(`'data-[a="b"]:p-[3px]'`), [`data-[a="b"]:p-[3px]`]);
  assert.deepEqual(offScale(`'[&[x="y"]]:p-[3px]'`), [`[&[x="y"]]:p-[3px]`]);
});

test("the allowed spellings and geometry still pass", () => {
  assert.deepEqual(
    offScale(`"leading-[normal] text-sm/[inherit] text-sm/[normal] h-[590px] grid-cols-[1fr_auto] w-[calc(100%-2rem)] text-[var(--x)] text-[clamp(14px,3.4cqi,17px)] text-[clamp(17px,6.25cqi,30px)]"`),
    [],
  );
  assert.deepEqual(offScale(`const sizes = ["text-[13px]"];`), ["text-[13px]"]);
});

test("a named step under any variant or important mark still passes", () => {
  assert.deepEqual(offScale(`"data-[state=open]:text-sm *:p-3 [&>svg]:mr-1 p-3! !p-3"`), []);
});

test("Tailwind's named steps pass, quarter spacing steps included", () => {
  assert.deepEqual(offScale(`"text-xs text-sm/5 text-xl tracking-widest leading-snug gap-x-4.5 py-0.75 -mr-2.5 p-3"`), []);
});

test("the keywords no default spells and the Reactor's fluid sizes pass", () => {
  assert.deepEqual(offScale(`"text-sm/[inherit] text-xl/[normal] max-wide:text-sm/[inherit] leading-[normal]"`), []);
  assert.deepEqual(offScale(`"text-[clamp(14px,3.4cqi,17px)] text-[clamp(17px,6.25cqi,30px)] text-[clamp(8px,2.5cqi,12px)]"`), []);
});

test("geometry, colours and regular expressions are not sizes of these kinds", () => {
  assert.deepEqual(offScale(`"h-[590px] min-h-[42px] w-[34px] max-h-[12em] grid-cols-[minmax(0,1fr)_auto] top-[45.42%] align-[3px] after:left-[18px]"`), []);
  assert.deepEqual(offScale(`"text-[#fff] bg-[#000]"`), []);
  assert.deepEqual(offScale(`const word = /[\\w.-]/; const lower = /[^a-z0-9]/;`), []);
});

test("ui/src has no off-scale size", () => {
  assert.deepEqual(check(fileURLToPath(new URL("../src", import.meta.url))), []);
});
