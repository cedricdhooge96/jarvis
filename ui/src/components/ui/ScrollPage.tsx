import type { ComponentProps } from "react";
import { recipe } from "./recipe";

/**
 * From the wide breakpoint `index.css` holds `html`, `body` and `#root` to the window and clips them (the HUD's columns
 * scroll inside, `ScrollArea`), so a screen of its own scrolls itself there: the window's height, its overflow
 * scrolled. Below it the page scrolls, as before: nothing here applies.
 */
const page = recipe({ base: "wide:h-full wide:overflow-y-auto", variants: {}, defaults: {} });

export type ScrollPageProps = Omit<ComponentProps<"div">, "className" | "style">;

/**
 * A screen of its own that scrolls as one page at every width (issue #4: the first launch's screens): the window's
 * whole width, so its scrollbar is at the window's edge while the screen's own frame inside keeps its column.
 */
export function ScrollPage(props: ScrollPageProps) {
  return <div {...props} className={page()} />;
}
