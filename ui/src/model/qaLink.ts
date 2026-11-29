/**
 * A QA link on another machine (spec §4.8): a Worker's `QA:` URL names `localhost`, which from
 * here finds nothing when the Worker's host is another machine. With a QA address on that host,
 * the HUD shows the link by that name. The Worker's own line stays as written, and with no
 * address so does the link (the tunnel's case, on an `ssh` host, is the engine's). Only the
 * desktop gets a tunnel: a remote client with no QA address gets a note, not a dead link. No DOM.
 */
import type { HostView } from "../protocol/generated/HostView";
import type { Item } from "../protocol/generated/Item";
import type { Role } from "./role";

/** A link's scheme, a local host and its port, up to where the host part ends; a scheme and a host name have no case. */
const LOCAL_HOST_PART = /^(https?:\/\/)?(?:localhost|127\.0\.0\.1|\[::1\])(:\d+)(?=[/?#]|$)/i;

/**
 * `url` with `localhost`, `127.0.0.1` or `[::1]` in its host part replaced by `address`. Port, path and
 * scheme stay, byte for byte. Any other host, a link with no port and the literal `n/a` are left
 * alone, and so is any link with no address.
 */
export function qaLink(url: string, address: string | null): string {
  if (address === null) {
    return url;
  }
  return url.replace(LOCAL_HOST_PART, (_part, scheme: string | undefined, port: string) => `${scheme ?? ""}${address}${port}`);
}

/** The QA address of the host `item`'s Worker runs on; none with no Worker, no host or no address. */
export function qaAddressOf(item: Pick<Item, "worker"> | undefined, hosts: readonly HostView[]): string | null {
  const host = item?.worker?.host;
  return hosts.find(({ name }) => name === host)?.settings.qaAddress ?? null;
}

/** A link's host part that is this machine's, with a port or not: from another device it finds nothing. */
const LOCAL_HOST = /^(?:https?:\/\/)?(?:localhost|127\.0\.0\.1|\[::1\])(?=[:/?#]|$)/i;

/** A web link's scheme: what the card opens, and drops from the text it shows. */
const WEB_SCHEME = /^https?:\/\//i;

/** What a remote client's QA card says instead of a local link while the host has no QA address (spec §4.8). */
export const QA_DESKTOP_ONLY = "This link opens only on the desktop, or set a QA address.";

/**
 * What a QA card's Open shows: a link (its text without the scheme), a text that is no web link
 * (`n/a`), or, on a remote client, a local URL with no QA address, which opens only on the desktop.
 */
export type QaOpen = { kind: "link"; href: string; text: string } | { kind: "text"; text: string } | { kind: "desktop-only"; text: string };

/** What `role` shows for a plan's `url` on a host whose QA address is `address`. */
export function qaOpen(url: string, address: string | null, role: Role): QaOpen {
  if (role === "remote" && address === null && LOCAL_HOST.test(url)) {
    return { kind: "desktop-only", text: url };
  }
  const href = qaLink(url, address);
  return WEB_SCHEME.test(href) ? { kind: "link", href, text: href.replace(WEB_SCHEME, "") } : { kind: "text", text: href };
}
