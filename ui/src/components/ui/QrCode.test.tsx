import { render, screen } from "@testing-library/react";
import { afterEach, expect, test } from "vitest";
import { cleanup } from "@testing-library/react";
import { renderUnicode } from "uqr";
import "../../index.css";
import { QrCode, QR_BORDER } from "./QrCode";

afterEach(cleanup);

const URL = "https://desk.tail-example.invalid/#pair=ABCD2345";

/** The dark modules the picture draws, as rows of `█` and `░`, read back from its path's unit squares. */
function drawn(svg: SVGSVGElement): string {
  const size = Number(svg.getAttribute("viewBox")?.split(" ")[2]);
  const rows = Array.from({ length: size }, () => Array.from({ length: size }, () => "░"));
  const d = svg.querySelector("[data-part=qr-modules]")?.getAttribute("d") ?? "";
  for (const [, x, y] of d.matchAll(/M(\d+) (\d+)h1v1h-1z/g)) {
    rows[Number(y)]![Number(x)] = "█";
  }
  return rows.map((row) => row.join("")).join("\n");
}

test("draws each dark module where the encoder puts it, row by row, with its quiet zone", () => {
  render(<QrCode value={URL} label="QR code to pair a phone" />);
  const svg = screen.getByRole("img", { name: "QR code to pair a phone" }) as unknown as SVGSVGElement;
  // The encoder's own picture of the same text: a transposed or shifted matrix differs from it.
  expect(drawn(svg)).toBe(renderUnicode(URL, { ecc: "M", border: QR_BORDER, blackChar: "█", whiteChar: "░" }));
  // The quiet zone is the light ground: no module in the first and last rows.
  expect(drawn(svg).split("\n")[0]).not.toContain("█");
});

test("the quiet zone is the 4 modules the QR standard asks, on each side", () => {
  expect(QR_BORDER).toBe(4);
  render(<QrCode value={URL} label="QR code to pair a phone" />);
  const rows = drawn(screen.getByRole("img", { name: "QR code to pair a phone" }) as unknown as SVGSVGElement).split("\n");
  for (const row of [...rows.slice(0, 4), ...rows.slice(-4)]) {
    expect(row).not.toContain("█");
  }
  for (const row of rows) {
    expect(row.slice(0, 4) + row.slice(-4)).not.toContain("█");
  }
  // The finder pattern starts right after the quiet zone.
  expect(rows[4]?.[4]).toBe("█");
});

test("dark modules on a light ground, from the HUD's tokens, so any phone's camera reads it", () => {
  render(<QrCode value={URL} label="QR code to pair a phone" />);
  const svg = screen.getByRole("img", { name: "QR code to pair a phone" });
  const ground = getComputedStyle(svg.querySelector("[data-part=qr-ground]")!).fill;
  const modules = getComputedStyle(svg.querySelector("[data-part=qr-modules]")!).fill;
  expect([ground, modules]).toEqual(["rgb(255, 255, 255)", "rgb(5, 9, 15)"]);
});

test("another text draws another picture", () => {
  const { unmount } = render(<QrCode value={URL} label="QR code" />);
  const first = drawn(screen.getByRole("img", { name: "QR code" }) as unknown as SVGSVGElement);
  unmount();
  render(<QrCode value={URL.replace("ABCD2345", "EFGH6789")} label="QR code" />);
  expect(drawn(screen.getByRole("img", { name: "QR code" }) as unknown as SVGSVGElement)).not.toBe(first);
});
