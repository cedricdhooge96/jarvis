import { describe, expect, test } from "vitest";
import type { Request } from "../protocol/generated/Request";
import { engineHeadline, hudStateOf, isReadOnly, lastDataLine, maySend, mayAnswer, READ_ONLY_TAG, readOnlyLine, roleOf } from "./role";

/** Every request the engine refuses from a remote client (`Request::remote_allowed`). */
const DESKTOP_ONLY_REQUESTS: Request["type"][] = [
  "hosts.set",
  "host.test",
  "gateway.set",
  "gateway.pair",
  "gateway.revoke",
  "remote.on",
  "remote.off",
  "remote.check",
  "dev.apply",
];

/** What a remote client may still send: the rest, `settings` and `repoSettings` (as inbox docs) and a Rescan included. */
const ANYWHERE_REQUESTS: Request["type"][] = [
  "inbox.add",
  "inbox.withdraw",
  "asset.put",
  "asset.get",
  "asset.delete",
  "host.rescan",
  "gateway.answer",
  "flow.preview",
  "flows.export",
  "flows.history",
  "flows.compare",
  "prompt.get",
];

describe("the role", () => {
  test("is the desktop with a shell, and remote without one (Ruling RB-11)", () => {
    expect(roleOf(true)).toBe("desktop");
    expect(roleOf(false)).toBe("remote");
  });
});

describe("what a role may send", () => {
  test("the desktop may send every request", () => {
    for (const type of [...DESKTOP_ONLY_REQUESTS, ...ANYWHERE_REQUESTS]) {
      expect([type, maySend("desktop", type)]).toEqual([type, true]);
    }
  });

  test("a remote client may not send what could break the host, as the engine refuses it", () => {
    for (const type of DESKTOP_ONLY_REQUESTS) {
      expect([type, maySend("remote", type)]).toEqual([type, false]);
    }
  });

  test("a remote client may send the rest: answers, settings, repository settings, assets and a Rescan", () => {
    for (const type of ANYWHERE_REQUESTS) {
      expect([type, maySend("remote", type)]).toEqual([type, true]);
    }
  });
});

describe("a Settings section a remote client only reads", () => {
  test("the Hosts and Gateway sections are read-only on a remote client, as the engine refuses their changes", () => {
    for (const section of ["hosts", "gateway"] as const) {
      expect([section, isReadOnly("remote", section)]).toEqual([section, true]);
      expect([section, isReadOnly("desktop", section)]).toEqual([section, false]);
    }
  });

  test("a read-only section says why in its own words, under one tag", () => {
    expect(READ_ONLY_TAG).toBe("Read only · changed at the desktop");
    expect(readOnlyLine("hosts")).toBe("Read only on this device. A wrong host setting can cut the desktop off, so hosts are changed there. Rescan works from here.");
    expect(readOnlyLine("gateway")).toBe(
      "Read only on this device. Turning it off, pairing and revoking are done at the desktop, so a lost device cannot pair another.",
    );
  });
});

describe("the engine banner's headline", () => {
  test("the desktop names the engine", () => {
    expect(engineHeadline("starting", "desktop")).toBe("Starting the engine…");
    expect(engineHeadline("restarting", "desktop")).toBe("The engine stopped; restarting…");
    expect(engineHeadline("stopped", "desktop")).toBe("Engine stopped");
    expect(engineHeadline("out-of-date", "desktop")).toBe("Engine out of date");
  });

  test("a remote tab names its connection to the desktop, and its own page when out of date", () => {
    expect(engineHeadline("starting", "remote")).toBe("Connecting to the desktop…");
    // Board 7.6's FAILS line: the desktop is off or asleep.
    expect(engineHeadline("restarting", "remote")).toBe("Jarvis is not reached.");
    expect(engineHeadline("stopped", "remote")).toBe("Engine stopped");
    expect(engineHeadline("out-of-date", "remote")).toBe("Page out of date");
  });
});

describe("the time of a remote tab's last data (board 7.6)", () => {
  test("is said at the minute, in the page's time zone", () => {
    expect(lastDataLine(Date.parse("2026-10-30T10:00:42.000Z"))).toMatch(/^Last data \d\d:\d\d\.$/);
  });

  test("says nothing before any data came", () => {
    expect(lastDataLine(null)).toBeNull();
  });
});

describe("an answer a remote client may not send", () => {
  test("a clean-up card's Remove is the desktop's (spec §10 rule 7), as the engine refuses it", () => {
    expect(mayAnswer("remote", "clean-up-acme-demo-108", "Remove")).toBe(false);
    expect(mayAnswer("remote", "clean-up-acme-demo-108-2", " remove ")).toBe(false);
    expect(mayAnswer("remote", "clean-up-acme-demo-108", "Keep")).toBe(true);
    expect(mayAnswer("desktop", "clean-up-acme-demo-108", "Remove")).toBe(true);
    expect(mayAnswer("remote", "acme-demo-101-1", "Remove")).toBe(true);
  });
});

describe("the state a script reads off the page", () => {
  test("is out-of-date while the engine says so, and nothing otherwise", () => {
    expect(hudStateOf("out-of-date")).toBe("out-of-date");
    expect(hudStateOf("ready")).toBeUndefined();
    expect(hudStateOf("restarting")).toBeUndefined();
  });
});
