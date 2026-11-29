import { readdirSync, readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { expect, test } from "vitest";

/*
 * `ui/public/` holds the only copy of the voice clips: the dev server and the build both serve it
 * as it is. The generator that made them is not in the tree: take `voice-clips.mjs` from the
 * tag `last-skill` of the private archive to make them again (Ruling 3C-P8).
 */
const PUBLIC = fileURLToPath(new URL("../../public/", import.meta.url));

const shipped = readdirSync(`${PUBLIC}clips`).toSorted();

test("the HUD carries clips", () => {
  expect(shipped.length).toBeGreaterThan(0);
});

test("every clip clips.json names is shipped", () => {
  const manifest = JSON.parse(readFileSync(`${PUBLIC}clips.json`, "utf8")) as Record<string, string>;
  expect(Object.values(manifest).map((path) => path.replace(/^clips\//, "")).toSorted()).toEqual(shipped);
});
