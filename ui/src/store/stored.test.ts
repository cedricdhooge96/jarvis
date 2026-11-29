import { afterEach, expect, test, vi } from "vitest";
import { readStored, safeStorage, writeStored, type KeyValueStorage } from "./stored";

afterEach(() => {
  vi.unstubAllGlobals();
});

/** A page's storage in memory. */
function memoryStorage(): KeyValueStorage & { values: Map<string, string> } {
  const values = new Map<string, string>();
  return {
    values,
    getItem: (key) => values.get(key) ?? null,
    setItem: (key, value) => void values.set(key, value),
  };
}

const blocked = () => new DOMException("blocked", "SecurityError");

const refusing: KeyValueStorage = {
  getItem() {
    throw blocked();
  },
  setItem() {
    throw blocked();
  },
};

test("readStored and writeStored go through the page's localStorage by default", () => {
  const page = memoryStorage();
  vi.stubGlobal("window", { localStorage: page });
  expect(readStored("jarvisHud.selected")).toBeNull();
  writeStored("jarvisHud.selected", "acme-demo-101");
  expect([readStored("jarvisHud.selected"), page.values.get("jarvisHud.selected")]).toEqual(["acme-demo-101", "acme-demo-101"]);
});

test("a storage that refuses reads null and writes nothing, without a throw", () => {
  expect(readStored("jarvisHud.selected", refusing)).toBeNull();
  expect(() => writeStored("jarvisHud.selected", "acme-demo-101", refusing)).not.toThrow();
  expect(readStored("jarvisHud.selected", null)).toBeNull();
});

test("safeStorage is null where the localStorage getter itself throws", () => {
  vi.stubGlobal("window", {
    get localStorage(): Storage {
      throw blocked();
    },
  });
  expect(safeStorage()).toBeNull();
  expect(readStored("jarvisHud.selected")).toBeNull();
  expect(() => writeStored("jarvisHud.selected", "acme-demo-101")).not.toThrow();
});
