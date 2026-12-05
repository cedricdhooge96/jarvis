import { describe, expect, test } from "vitest";
import type { HostView } from "../protocol/generated/HostView";
import qaLinkCases from "../../../fixtures/port-cases/qa-link.json" with { type: "json" };
import { QA_DESKTOP_ONLY, qaAddressOf, qaLink, qaOpen } from "./qaLink";

const ADDRESS = "acme-box.ts.net";

function host(name: string, qaAddress: string | null): HostView {
  return {
    name,
    kind: { type: "ssh", alias: name },
    settings: { claudePath: null, ghPath: null, cloneRoots: [], qaAddress, agentsAtOnce: 2, agents: true, buildsAtOnce: null, callsAtOnce: 4 },
    state: { type: "ok" },
    probe: null,
    auth: null,
    clones: [],
    cloneRoots: [],
    cloneFolder: null,
    awaited: false,
    actions: [],
    account: { kind: "none" },
  };
}

describe("qaLink", () => {
  // The engine's tunnel reads the same cases (`domain::qa`), so the two sides agree on what is local.
  test.each(qaLinkCases.cases)("$name: $url", ({ url, address, link }) => {
    expect(qaLink(url, address)).toBe(link);
  });
});

describe("qaAddressOf", () => {
  const HOSTS = [host("acme-box", ADDRESS), host("globex-box", null)];
  const onHost = (name: string) => ({ worker: { state: "blocked" as const, port: 3101, host: name } });

  test("is the address of the host the Item's Worker runs on", () => {
    expect(qaAddressOf(onHost("acme-box"), HOSTS)).toBe(ADDRESS);
  });

  test("is none for a host with no address, a host no longer listed, a Worker with no host, no Worker and no Item", () => {
    expect(qaAddressOf(onHost("globex-box"), HOSTS)).toBeNull();
    expect(qaAddressOf(onHost("gone-box"), HOSTS)).toBeNull();
    expect(qaAddressOf({ worker: { state: "blocked", port: 3101 } }, HOSTS)).toBeNull();
    expect(qaAddressOf({ worker: null }, HOSTS)).toBeNull();
    expect(qaAddressOf(undefined, HOSTS)).toBeNull();
  });
});

describe("qaOpen: what a QA card's Open shows in a role", () => {
  test("the desktop links a local URL as written, or by the host's QA address", () => {
    expect(qaOpen("http://localhost:3101/runs", null, "desktop")).toEqual({ kind: "link", href: "http://localhost:3101/runs", text: "localhost:3101/runs" });
    expect(qaOpen("http://localhost:3101/runs", ADDRESS, "desktop")).toEqual({ kind: "link", href: `http://${ADDRESS}:3101/runs`, text: `${ADDRESS}:3101/runs` });
  });

  test("a remote client links a local URL by the host's QA address", () => {
    expect(qaOpen("http://127.0.0.1:3101/runs", ADDRESS, "remote")).toEqual({ kind: "link", href: `http://${ADDRESS}:3101/runs`, text: `${ADDRESS}:3101/runs` });
  });

  test("a remote client with no QA address gets no dead local link, but the note (spec 4.8)", () => {
    for (const url of ["http://localhost:3101/runs", "HTTP://LOCALHOST:3101", "https://[::1]:8443/a", "localhost:3101/runs", "http://localhost/runs"]) {
      expect([url, qaOpen(url, null, "remote")]).toEqual([url, { kind: "desktop-only", text: url }]);
    }
    expect(QA_DESKTOP_ONLY).toBe("This link opens only on the desktop, or set a QA address.");
  });

  test("a URL on another host is a link in either role", () => {
    expect(qaOpen("HTTPS://acme.example/runs", null, "remote")).toEqual({ kind: "link", href: "HTTPS://acme.example/runs", text: "acme.example/runs" });
    expect(qaOpen("http://localhost.acme.example:3101/", null, "remote")).toEqual({ kind: "link", href: "http://localhost.acme.example:3101/", text: "localhost.acme.example:3101/" });
  });

  test("a text that is no web link is shown as written in either role", () => {
    expect(qaOpen("n/a", null, "remote")).toEqual({ kind: "text", text: "n/a" });
    expect(qaOpen("n/a", null, "desktop")).toEqual({ kind: "text", text: "n/a" });
  });
});
