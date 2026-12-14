import { useEffect, useId, useRef, useState, type FormEvent, type RefObject } from "react";
import { useSendLock } from "../hooks/useSendLock";
import { useWide } from "../hooks/useWide";
import { inboxNewBatch } from "../model/inboxDocs";
import { parseSource, reviewsPreviewOf, sourceCards, sourceName, SOURCE_CARDS, type SourceKind } from "../model/sources";
import type { Source } from "../protocol/generated/Source";
import type { SourcePreview } from "../protocol/generated/SourcePreview";
import { sourcePreviewOf } from "../transport/transport";
import { errorText, replyError, sendDoc, type Send } from "./send";
import { Button } from "./ui/Button";
import { ChoiceCards } from "./ui/ChoiceCards";
import { Dialog } from "./ui/Dialog";
import { Ink } from "./ui/Ink";
import { PrList } from "./ui/PrList";
import { Switch } from "./ui/Switch";
import { TextField } from "./ui/TextField";

/** The dialog's one send: a second press in the same tick, before the locked render, writes nothing. */
const CREATING = "create";

/** How long the line rests before Jarvis is asked what it reads (one `source.preview` per pause, not per key). */
const PREVIEW_AFTER_MS = 300;

/** Board 4.3 opens on the epic card. */
const FIRST_CARD: SourceKind = "epic";

/** The Reviews source is the user's own requests: a line would name nothing more. */
const REVIEWS: Source = { type: "reviews" };

export type NewBatchProps = {
  open: boolean;
  onClose(): void;
  /** The header's + New batch, which takes the focus back on close. */
  returnFocus: RefObject<HTMLElement | null>;
  send: Send;
  /** The clock the doc is stamped by. */
  now(): number;
  /** Shows a failed write in the banner, or clears it with null. */
  onNotice(text: string | null): void;
  /** The batch went through: the HUD says so. */
  onSent(): void;
  /** A Reviews batch is open (`reviewsBatchOpen`): its source card is gone, as the engine refuses a second one (board R.1). */
  reviewsOpen: boolean;
};

/**
 * New batch (board 4.3, spec §5.4, D13): a source card, its one field, what Jarvis understood of it (`source.preview`,
 * asked once the typing rests), on the Board view card "Only issues assigned to me" (issue #12, on by default: the view's
 * filter gets `assignee:@me`), the batch's name (the source's until the user names it, which says whose issues a board
 * takes), then Create batch, one `newBatch` doc. A batch has no agents at once of its own (issue #35): the machine's,
 * Settings › Limits and usage, is the one limit. A line that names no source says what it needs, and so does a source Jarvis finds
 * nothing behind; both keep Create off, and so does a preview not answered yet. A preview Jarvis cannot answer says
 * why and leaves Create on: the engine reads the source again when it takes the doc. A failed write says why in the dialog and the banner and keeps what was
 * typed; a sent one clears the form and closes the dialog. A remote tab may create a batch (the engine's gate allows
 * `newBatch` and `source.preview` from a paired browser: a batch is work, spec §5.7).
 *
 * Board R.1's sixth card, "PRs that request my review", has no line: Jarvis previews the search at once, and the dialog
 * says what the search is and that nothing reads a PR before Start. The card is gone while a Reviews batch is open.
 */
export function NewBatch({ open, onClose, returnFocus, send, now, onNotice, onSent, reviewsOpen }: NewBatchProps) {
  const [chosen, setChosen] = useState<SourceKind>(FIRST_CARD);
  const offered = sourceCards(reviewsOpen);
  // A Reviews batch made while its card stays picked takes the card away: the pick falls back to the first card.
  const picked = offered.some((each) => each.kind === chosen) ? chosen : FIRST_CARD;
  const [line, setLine] = useState("");
  // Issue #12: the Board view card's "Only issues assigned to me", on by default.
  const [onlyMine, setOnlyMine] = useState(true);
  // The name the user typed; null while it follows the source.
  const [typedName, setTypedName] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const lock = useSendLock();
  const readId = useId();
  const parsed = picked === "reviews" ? { source: REVIEWS, error: null } : parseSource(line, picked, onlyMine);
  const { source } = parsed;
  // A keyword or a link wins over the card: the card of what the line reads as shows checked.
  const kind = source?.type ?? picked;
  const card = SOURCE_CARDS.find((each) => each.kind === kind) ?? SOURCE_CARDS[0]!;
  const read = useSourcePreview(send, source);
  const name = typedName ?? (source === null ? "" : sourceName(source));
  // Create waits for Jarvis's answer: nothing shows a `newBatch` doc the engine refuses later. A preview Jarvis
  // cannot answer leaves it on: the engine reads the source again when it takes the doc.
  const canCreate = source !== null && ((read.state === "read" && read.preview.error === null) || read.state === "failed") && !lock.has(CREATING);

  /** A card asks for its own field: the line empties. The focus stays on the card, so the arrow keys go on picking. */
  function pick(next: SourceKind) {
    setChosen(next);
    setLine("");
  }

  function close() {
    setError(null);
    onClose();
  }

  async function create(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (source === null || !canCreate || !lock.start(CREATING)) {
      return;
    }
    const doc = inboxNewBatch({ source, name, now: now() });
    const sent = await sendDoc(send, doc, "New batch", (notice) => {
      setError(notice);
      onNotice(notice);
    });
    lock.finish(CREATING);
    if (!sent) {
      return;
    }
    setChosen(FIRST_CARD);
    setLine("");
    setOnlyMine(true);
    setTypedName(null);
    close();
    onSent();
  }

  return (
    <Dialog open={open} onClose={close} returnFocus={returnFocus} size="wide" data-part="new-batch-dialog">
      <Dialog.Form data-action="new-batch" onSubmit={(event) => void create(event)}>
        <Dialog.Title tone="accent">New batch</Dialog.Title>
        <ChoiceCards
          label="Source"
          value={kind}
          options={offered.map(({ kind: value, title, detail }) => ({ value, title, detail }))}
          onValueChange={pick}
          data-part="source-cards"
        />
        {card.field === null ? null : (
          <TextField
            label={card.field}
            name="source"
            data-part="source-line"
            typing="verbatim"
            placeholder={card.placeholder}
            aria-describedby={readId}
            value={line}
            onChange={(event) => setLine(event.target.value)}
          />
        )}
        {kind === "view" ? (
          <Switch
            checked={onlyMine}
            label="Only issues assigned to me"
            data-part="only-mine"
            onCheckedChange={setOnlyMine}
          />
        ) : null}
        <ReadBack id={readId} parsedError={parsed.error} hasSource={source !== null} read={read} />
        {kind === "reviews" ? (
          <>
            <ReviewsRead read={read} />
            <Dialog.Note data-part="reviews-terms">
              GitHub search{" "}
              <Ink tone="idle" face="mono">
                review-requested:@me
              </Ink>
              . It costs no tokens. Nothing reads a PR before Start.
            </Dialog.Note>
          </>
        ) : null}
        <TextField label="Name" name="name" data-part="batch-name" autoComplete="off" value={name} onChange={(event) => setTypedName(event.target.value)} />
        <Dialog.Error data-part="new-batch-error">{error}</Dialog.Error>
        <Dialog.Actions>
          <Button variant="dim" data-action="close-dialog" data-dialog="new-batch" onClick={close}>
            Cancel
          </Button>
          <Button variant="primary" type="submit" data-part="new-batch-submit" disabled={!canCreate}>
            Create batch
          </Button>
        </Dialog.Actions>
      </Dialog.Form>
    </Dialog>
  );
}

/** What Jarvis made of the source so far: nothing asked, being read, its answer, or why it could not answer. */
type Read = { state: "none" } | { state: "reading" } | { state: "read"; preview: SourcePreview } | { state: "failed"; why: string };

/**
 * Jarvis's preview of `source` (`source.preview`, D13), asked once the line rests for `PREVIEW_AFTER_MS`. An answer
 * shows only while the line still reads as the source it answers, and a reply to an older request is dropped, as Pick
 * issues does: an old Understood line never stands under new text.
 */
function useSourcePreview(send: Send, source: Source | null): Read {
  const key = source === null ? null : JSON.stringify(source);
  const [answered, setAnswered] = useState<{ key: string; read: Read } | null>(null);
  const asked = useRef(0);

  useEffect(() => {
    if (key === null) {
      return;
    }
    const timer = window.setTimeout(() => {
      asked.current += 1;
      const round = asked.current;
      const show = (read: Read) => {
        if (round === asked.current) {
          setAnswered({ key, read });
        }
      };
      send({ type: "source.preview", req: `preview-${round}`, source: JSON.parse(key) as Source }).then(
        (reply) => {
          if (!reply.ok) {
            show({ state: "failed", why: replyError(reply) });
            return;
          }
          try {
            show({ state: "read", preview: sourcePreviewOf(reply.result) });
          } catch (error) {
            show({ state: "failed", why: errorText(error) });
          }
        },
        (error: unknown) => show({ state: "failed", why: errorText(error) }),
      );
    }, PREVIEW_AFTER_MS);
    return () => window.clearTimeout(timer);
  }, [send, key]);

  if (key === null) {
    return { state: "none" };
  }
  return answered?.key === key ? answered.read : { state: "reading" };
}

type ReadBackProps = { id: string; parsedError: string | null; hasSource: boolean; read: Read };

/** Board 4.3's line under the field: Understood and what Jarvis read, or (its FAILS) what it read and what it needs. */
function ReadBack({ id, parsedError, hasSource, read }: ReadBackProps) {
  if (!hasSource) {
    return parsedError === null ? (
      <Dialog.Status id={id} tone="reading" data-part="source-read" />
    ) : (
      <Dialog.Status id={id} tone="refused" data-part="source-read">
        {parsedError}
      </Dialog.Status>
    );
  }
  switch (read.state) {
    case "none":
    case "reading":
      return (
        <Dialog.Status id={id} tone="reading" data-part="source-read">
          Jarvis reads the source…
        </Dialog.Status>
      );
    case "failed":
      return (
        <Dialog.Status id={id} tone="reading" data-part="source-read">
          Jarvis could not read the source: {read.why}
        </Dialog.Status>
      );
    case "read": {
      // Board R.1 says what the Reviews search found under Read, with its repositories; board 4.3's sources say Understood.
      const reviews = reviewsPreviewOf(read.preview);
      return read.preview.error === null ? (
        <Dialog.Status id={id} tone="read" caption={reviews === null ? "Understood" : "Read"} data-part="source-read">
          {reviews?.line ?? read.preview.understood}
        </Dialog.Status>
      ) : (
        <Dialog.Status id={id} tone="refused" data-part="source-read">
          {read.preview.error}
        </Dialog.Status>
      );
    }
  }
}

/** Board R.1's PRs under the Read line: the first ones the search found, then how many more and the drafts. */
function ReviewsRead({ read }: { read: Read }) {
  // Board R.1's phone lists 3 PRs: 5 would push the name and Create below the fold.
  const shown = useWide() ? Infinity : 3;
  const reviews = read.state === "read" && read.preview.error === null ? reviewsPreviewOf(read.preview, shown) : null;
  if (reviews === null) {
    return null;
  }
  return (
    <>
      {reviews.rows.length > 0 ? <PrList lines={reviews.rows} aria-label="Open review requests" linePart="review-request" /> : null}
      {reviews.more === null ? null : <Dialog.Note data-part="reviews-more">{reviews.more}</Dialog.Note>}
    </>
  );
}
