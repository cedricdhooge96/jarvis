import { Fragment } from "react";
import type { ViewModel } from "../model/hud";

/**
 * The usage line's words (D10, board 5.1): `5h <p>% · 7d <p>%`, each window its own span so a hot one reads red. The
 * caller places it: under the reactor on a desktop, in the folded hive's head on a phone (board 7.6).
 */
export function UsageLine({ usage }: { usage: NonNullable<ViewModel["usage"]> }) {
  return usage.windows.map(({ key, used, isHot }, index) => (
    <Fragment key={key}>
      {index > 0 ? " · " : null}
      <span className={isHot ? "whitespace-nowrap text-danger" : "whitespace-nowrap"} data-window={key}>
        {`${key} ${used}%`}
      </span>
    </Fragment>
  ));
}
