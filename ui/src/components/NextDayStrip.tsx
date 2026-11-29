import type { AwaySummary } from "../model/nextDay";
import { awayWords } from "../model/nextDay";
import { Banner } from "./ui/Banner";
import { Button } from "./ui/Button";
import { IconButton } from "./ui/IconButton";
import { Ink } from "./ui/Ink";
import { Label } from "./ui/Label";
import { CloseIcon } from "./ui/LineIcon";

export type NextDayStripProps = {
  summary: AwaySummary;
  /** The time now (ms): the break's start reads "18:04" today, "Fri 18:04" this week. */
  now: number;
  /** Show: the hive shows those Items, and the strip goes. */
  onShow(): void;
  /** ✕: the strip goes. */
  onClose(): void;
};

/**
 * The next-day strip above Needs you (board 7.1, D8 P3-E A): "While you were away (since Fri 18:04): 2 merged · 1 needs
 * you · 1 blocked", each count in its owner's colour (board 0.1: merged green, the user's gold, blocked red), with Show
 * and ✕. It stays until one of them.
 *
 * "Away" (D8, Ruling R26) is an hour or more with the app closed, the window hidden to the tray or minimised (the
 * shell's word), the page hidden, or the machine asleep (`useAway`). A screen lock while the machine stays awake and
 * the window stays shown has no portable signal: it counts only where the system hides or minimises the window.
 */
export function NextDayStrip({ summary, now, onShow, onClose }: NextDayStripProps) {
  // Each count stays on one line: "2 merged" never breaks after its number.
  const words = Object.fromEntries(Object.entries(awayWords(summary, now)).map(([key, text]) => [key, text.replaceAll(" ", "\u00a0")])) as ReturnType<typeof awayWords>;
  return (
    <Banner as="div" tone="news" data-part="next-day">
      {/* Board 7.1 in the right column's width: the caption with Show and ✕, then the counts, two lines on every width. */}
      <Banner.Bar lead={<Label tone="accent">While you were away</Label>}>
        <Button data-action="away-show" onClick={onShow}>
          Show
        </Button>
        <IconButton aria-label="Close the strip" data-action="away-close" icon={<CloseIcon />} onClick={onClose} />
      </Banner.Bar>
      <p className="m-0">
        ({words.since}): <Ink tone="success">{words.merged}</Ink> · <Ink tone="attention">{words.needsYou}</Ink> · <Ink tone="danger">{words.blocked}</Ink>
      </p>
    </Banner>
  );
}
