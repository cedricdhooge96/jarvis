import type { ReactNode } from "react";
import { recipe } from "./recipe";

/** `.type-badge.m`: the Item's type in a small mono box before its title (not a link); 14px on the phone, which has no text under 12px. */
const typeBadge = recipe({
  base: "mr-2.5 inline-flex h-[22px] items-center border border-edge bg-accent-tint px-2 align-[3px] font-mono text-xs max-wide:text-sm/5 font-normal tracking-widest text-accent",
  variants: {},
  defaults: {},
});

/**
 * The Item type badge before the panel's title. A plain `span`: the link badge is `Badge`, an
 * explicit variant component of its own (Ruling C13).
 */
export function TypeBadge({ children }: { children: ReactNode }) {
  return <span className={typeBadge()}>{children}</span>;
}
