import type { MouseEvent } from "react";
import type { OpenLink } from "../../transport/opener";

const MIDDLE_BUTTON = 1;

/**
 * A link's click and middle-click handlers: both open `url` through `open`, outside the HUD, and
 * the webview never navigates. The `href` stays for assistive technology.
 */
export function followHandlers(url: string, open: OpenLink) {
  const follow = (event: MouseEvent<HTMLAnchorElement>) => {
    event.preventDefault();
    open(url);
  };
  return {
    onClick: follow,
    onAuxClick: (event: MouseEvent<HTMLAnchorElement>) => {
      if (event.button === MIDDLE_BUTTON) {
        follow(event);
      }
    },
  };
}
