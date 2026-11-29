import type { ReactNode } from "react";
import type { Link } from "../protocol/generated/Link";
import { openLink, type OpenLink } from "../transport/opener";
import { Badge } from "./ui/Badge";

/**
 * The https links of an Item as badges, then the chips the caller adds after them in the same row (the Item panel's
 * repository and batch, boards 5.14 and 4.5); nothing when there is neither (`linksMarkup`). A click opens the link
 * outside the HUD through `open`; the `href` stays for assistive technology.
 */
export function Links({ links, open = openLink, children, ...div }: { links: readonly Link[]; open?: OpenLink; children?: ReactNode; "data-part"?: string }) {
  const safe = links.filter((link) => /^https:\/\//.test(link.url));
  if (safe.length === 0 && (children === undefined || children === null)) {
    return null;
  }
  return (
    <div {...div} className="links flex flex-wrap items-center gap-1.5">
      {safe.map((link) => (
        <Badge key={`${link.url} ${link.label}`} link={link} open={open} />
      ))}
      {children}
    </div>
  );
}
