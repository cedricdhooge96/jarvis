import type { ComponentProps, ReactNode } from "react";
import { recipe } from "./recipe";
import { FOCUS_RING } from "./focusRing";
import { PRESSED } from "./pressed";
import { useTooltip } from "./Tooltip";

/**
 * The icon controls: an outlined 44px square, the icon centred. On the
 * phone the 12px side padding stays, so the 22px icon sits in an 18px content box there (44px less two 1px borders and two
 * 12px paddings, under `border-box`). It takes no grid cell: `IconButton.Group` is placed.
 */
const iconButton = recipe({
  base: `grid size-11 flex-none cursor-pointer place-items-center border border-accent bg-transparent p-0 text-accent max-wide:px-3 hover:not-disabled:not-aria-disabled:border-accent-hover hover:not-disabled:not-aria-disabled:text-accent-hover ${PRESSED.accent} ${FOCUS_RING} disabled:cursor-not-allowed disabled:border-edge disabled:text-fg-muted aria-disabled:cursor-not-allowed aria-disabled:border-edge aria-disabled:text-fg-muted`,
  variants: {},
  defaults: {},
});

/**
 * A row of icon buttons. `place: "settings"` puts it in the HUD grid's `settings` cell by name
 * (sound, notifications and Settings): auto-placed, it would fall into the `actions` track, which
 * the start screen leaves empty. Left out, the row takes no cell.
 */
const group = recipe({
  base: "flex flex-none items-center gap-2",
  variants: {
    place: {
      none: "",
      settings: "[grid-area:settings]",
    },
  },
  defaults: { place: "none" },
});

export type IconButtonProps = Omit<ComponentProps<"button">, "className" | "style" | "children" | "aria-label"> & {
  /** An icon says nothing to a screen reader, so the name is required; its tooltip shows the same words. */
  "aria-label": string;
  icon: ReactNode;
};

/**
 * A button that shows only an icon, named by its required `aria-label`, which its tooltip shows
 * under a hovering mouse and on keyboard focus (`useTooltip`): no icon button ships without one.
 */
function IconButtonRoot({ icon, type = "button", ...rest }: IconButtonProps) {
  const { trigger, tooltip } = useTooltip<HTMLButtonElement>(rest["aria-label"], rest);
  return (
    <>
      <button type={type} {...rest} {...trigger} className={iconButton()}>
        {icon}
      </button>
      {tooltip}
    </>
  );
}

export type IconButtonGroupProps = Omit<ComponentProps<"div">, "className" | "style"> & {
  /** The HUD grid cell it takes by name; none by default. */
  place?: "settings";
};

/** Icon buttons side by side, 8px apart. */
function IconButtonGroup({ place, ...rest }: IconButtonGroupProps) {
  return <div {...rest} className={group({ place: place ?? "none" })} />;
}

export const IconButton = Object.assign(IconButtonRoot, { Group: IconButtonGroup });
