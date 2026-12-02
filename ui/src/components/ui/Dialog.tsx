import { createContext, use, useEffect, useId, useLayoutEffect, useRef, useState, type ComponentProps, type ReactNode, type Ref, type RefObject } from "react";
import { Help, HELP_LINE } from "./Help";
import { Label } from "./Label";
import { IconButton, type IconButtonProps } from "./IconButton";
import { BackIcon, CloseIcon, LockIcon } from "./LineIcon";
import { recipe } from "./recipe";
import { textLine } from "./textLine";

/**
 * `.dialog` and its parts. Preflight zeroes every margin, so a boxed modal dialog takes back the
 * UA's `margin: auto` that centres it, and its line border; a `page` fills the window, so it has
 * neither. The padding is each size's: a `page` has none, its parts pad themselves.
 */
const dialog = recipe({
  base: "bg-surface-panel text-fg backdrop:bg-surface-scrim",
  variants: {
    size: {
      regular: "m-auto w-[min(460px,calc(100vw-32px))] border border-edge p-5",
      wide: "m-auto w-[min(640px,calc(100vw-32px))] border border-edge p-5",
      // One card held wide over the main area (board 4.4's start card for a batch): no frame, no ground and no padding
      // of its own, the card's are; 1040px at most, 48px clear of each edge of the window, over the scrim.
      card: "m-auto w-[min(1040px,calc(100vw-96px))] max-w-none border-0 bg-transparent p-0",
      // The whole window on every width (the user's look: Settings full screen; the phone's edges, so
      // nothing of the page shows through). Below the wide breakpoint a column whose `Dialog.Main`
      // scrolls between the head and the foot; at it the head across the top, `Dialog.Nav` on the
      // left the full height under it, `Dialog.Main` beside it and `Dialog.Foot` under the main.
      // `max-*-none` lifts the UA's modal bounds. The dialog itself never scrolls, by a script or a
      // focused field either (`overflow: clip`, not `hidden`, which a script can scroll), and its
      // layout is behind `open:`, so a closed one keeps the UA's `display: none`.
      page: "m-0 h-dvh max-h-none w-full max-w-none overflow-clip border-0 p-0 open:flex open:flex-col wide:grid-cols-[auto_minmax(0,1fr)] wide:grid-rows-[auto_minmax(0,1fr)_auto] wide:open:grid",
      // A bottom sheet over a page (board 3.6's phone: a step's deep settings): the window's width, at its foot, 85% of its
      // height at most, scrolling inside itself, under the accent's top edge.
      sheet: "mx-0 mt-auto mb-0 max-h-[85dvh] w-full max-w-none overflow-y-auto border-0 border-t-2 border-accent p-5",
      // A `page` for one picture (`ImageViewer`): below the wide breakpoint the whole window; at it a
      // panel of min(1200px, 100vw - 48px) by min(760px, 100vh - 48px), centred, with its line border.
      viewer: "m-auto w-full overflow-clip border border-edge p-0 open:flex open:flex-col max-wide:mx-auto max-wide:my-0 max-wide:h-dvh max-wide:max-h-none max-wide:max-w-none max-wide:border-0 wide:h-[min(760px,calc(100vh-48px))] wide:max-h-none wide:w-[min(1200px,calc(100vw-48px))] wide:max-w-none wide:grid-cols-[auto_minmax(0,1fr)] wide:grid-rows-[auto_minmax(0,1fr)_auto] wide:open:grid",
    },
  },
  defaults: { size: "regular" },
});

/** A `page` dialog's parts, placed in its column below the wide breakpoint and in its grid at it. */
const pagePart = recipe({
  base: "min-w-0",
  variants: {
    part: {
      head: "flex shrink-0 items-center justify-between gap-3 border-b border-edge px-5 py-3 wide:col-span-2",
      nav: "shrink-0 wide:col-start-1 wide:row-span-2 wide:row-start-2 wide:min-h-0 wide:overflow-y-auto",
      // `relative`: what it holds out of the flow (a visually hidden label) scrolls with it, never past the dialog.
      // Its content takes the whole width beside the rail, up to ultra-wide (issue #60): a section lays its parts out
      // in columns that come as the width grows (`Columns`), and its running text keeps a readable measure, 65
      // characters at most (`max-w-prose` on each paragraph), so no line runs the width of a 3440px window.
      main: "relative min-h-0 flex-1 overflow-y-auto p-5 wide:col-start-2 wide:row-start-2 [&_p]:max-w-prose",
      foot: "shrink-0 wide:col-start-2 wide:row-start-3",
    },
  },
  defaults: { part: "main" },
});

const form = recipe({ base: "flex flex-col gap-2.5", variants: {}, defaults: {} });

// A page's title takes the focus the page opens with (a programmatic focus): no ring, as it is no control.
const titleLook = recipe({
  base: "font-display text-base font-medium tracking-widest outline-none",
  // `accent`: the boards' `.o.cy` title, cyan capitals (board 4.1's ADD WORK).
  variants: { tone: { plain: "", accent: "text-accent uppercase" } },
  defaults: { tone: "plain" },
});

/** The dialog's title: `hidden` keeps it naming the dialog, unseen, while a page's head bar shows a screen's Back and name. */
const titleShown = recipe({ base: "", variants: { look: { shown: "", hidden: "sr-only" } }, defaults: { look: "shown" } });

/** `.dialog-actions`: at the end of the row. */
const actions = recipe({
  base: "flex justify-end gap-2",
  // With a lead control the row wraps: the lead first, the buttons at the end, or on a row of their own.
  variants: { lead: { none: "", start: "flex-wrap items-center" } },
  defaults: { lead: "none" },
});

/** The dialog's title: its id, which names the dialog, whether it takes the focus the dialog opens with, and its sign that it is there. */
type TitleSlot = { id: string; focusable: boolean; mounted(): () => void };

const TitleContext = createContext<TitleSlot | null>(null);

/** The open modal Dialogs, the last one on top: an Escape is the top one's. */
const opened: HTMLDialogElement[] = [];

function leaveOpened(element: HTMLDialogElement): void {
  const at = opened.indexOf(element);
  if (at !== -1) {
    opened.splice(at, 1);
  }
}

/**
 * Why a dialog closed by itself: `asked`, the page answered the request (an Escape, or a `cancel`
 * it could refuse, which `onCancel` let through); `forced`, a close the page could not refuse (a
 * `cancel` the browser no longer lets it refuse: Chromium's close watcher allows one refusal per
 * user activation, so Android's second system Back) or one with no request before it.
 */
export type CloseReason = "asked" | "forced";

export type DialogProps = Omit<ComponentProps<"dialog">, "className" | "style" | "open" | "onClose" | "onCancel" | "ref"> & {
  /** Whether the dialog shows, as a modal over the page. */
  open: boolean;
  /**
   * The dialog closed by itself (Escape, a back gesture), and why (`CloseReason`): the caller's
   * `open` follows. A close the caller makes, by setting `open` false, is not reported back, so a
   * Cancel that calls it runs it once.
   */
  onClose(reason: CloseReason): void;
  /**
   * The user asks to close it (Escape, or another close request's native `cancel`): `false` keeps
   * it open, so the caller can ask first ("Discard 2 changes?"); `true`, or no `onCancel`, lets it
   * close and `onClose` reports it. Escape is asked on the key, every time; another request only
   * while the browser lets the page refuse its `cancel` (`event.cancelable`).
   */
  onCancel?(): boolean;
  /** What takes the focus back once the dialog closes: the control that opened it. */
  returnFocus: RefObject<HTMLElement | null>;
  /**
   * `wide` for a table's columns or New batch's cards (board 4.3), `card` for one Question card held wide over the main
   * area (board 4.4's start card: the card is its frame), `page` for a screen of its own, the whole window
   * (Settings: `Dialog.Head`, `.Nav`, `.Main`, `.Foot`); `regular` by default. A `page` opens with its title
   * focused, so on the phone no field raises the keyboard over it; a caller that wants a field
   * focused focuses it once open, on a wide screen only. `viewer` is a `page` for one picture
   * (`ImageViewer`), the whole window below the wide breakpoint; it holds no field, so it opens on
   * its first control.
   */
  size?: "regular" | "wide" | "card" | "page" | "viewer" | "sheet";
  /**
   * The id of the heading inside that names the dialog, when it holds one of its own (a `card` dialog: the card's
   * `Card.Title`, so a screen reader meets the heading once); with it the dialog holds no `Dialog.Title`.
   */
  labelledBy?: string;
};

/**
 * A native `<dialog>`, opened with `showModal()`: the modal dialog is the focus trap, since the
 * rest of the page turns inert, and Escape closes it (on the key; another close request, such as a
 * back gesture, through the native `cancel`). It stays in the page
 * while closed. Every close, Escape or the caller's, gives the focus
 * back to `returnFocus`, in the same task: Chromium would return it to whatever held it before, and
 * on macOS a mouse click does not focus the opener. It is named by its `Dialog.Title`; one without throws.
 */
function DialogRoot({ open, onClose, onCancel, returnFocus, size = "regular", labelledBy, children, ...rest }: DialogProps) {
  const ref = useRef<HTMLDialogElement>(null);
  const titleId = useId();
  const titles = useRef(0);
  const [title] = useState<TitleSlot>(() => ({
    id: titleId,
    focusable: size === "page",
    mounted() {
      titles.current += 1;
      return () => {
        titles.current -= 1;
      };
    },
  }));
  // A part's layout effect runs before its dialog's: by now every title has said it is there.
  useLayoutEffect(() => {
    if (titles.current === 0 && labelledBy === undefined) {
      throw new Error("A Dialog is named by its Dialog.Title: render one inside it");
    }
  });
  // The latest callbacks, for the `close` and `cancel` listeners.
  const latest = useRef({ onClose, onCancel, returnFocus });
  useEffect(() => {
    latest.current = { onClose, onCancel, returnFocus };
  });
  // The page answered the request a close by the browser follows (`asked`); any other such close
  // is `forced`. The `close` event is queued after the request, so the answer waits here for it.
  const letThrough = useRef(false);
  // This showing was closed in full by the dialog itself (`closeNow`): set there, cleared at
  // `showModal`. Its `close` event, whenever it comes (after a reopen, or never: WebKit can drop
  // one, and a cleaned-up listener misses one), does nothing; a flag per showing, not a count of
  // events owed, so a lost event cannot swallow the next close the browser makes.
  const finished = useRef(false);
  // Closes the dialog in full in the same task: off the open dialogs, reported (`reason`; none for
  // the caller's own close, which is not reported back) and the focus given back. `close()` runs
  // Chromium's close steps at once, which focus whatever held the focus before the dialog opened,
  // while the `close` event comes a task later (a frame later, under load): a close finished only
  // there leaves the page on the wrong control, and the caller's `open` stale, in between.
  const closeNow = useRef((element: HTMLDialogElement, reason: CloseReason | null) => {
    finished.current = true;
    element.close();
    leaveOpened(element);
    if (reason !== null) {
      latest.current.onClose(reason);
    }
    latest.current.returnFocus.current?.focus();
  });

  useEffect(() => {
    const element = ref.current;
    if (!element) {
      return;
    }
    // A close the browser made (a back gesture): reported and the focus given back here, the first
    // chance it has. Not the event of a close the dialog finished itself, nor one that comes once
    // the dialog is open again.
    const closed = () => {
      if (element.open || finished.current) {
        return;
      }
      const reason: CloseReason = letThrough.current ? "asked" : "forced";
      letThrough.current = false;
      leaveOpened(element);
      latest.current.onClose(reason);
      latest.current.returnFocus.current?.focus();
    };
    // The dialog answers Escape itself, on the key, so the focus goes back in the same task
    // (`closeNow`), and a dialog with `onCancel` asks every time: Chromium's close watcher lets the
    // page refuse a `cancel` only once per user activation, and an Escape is none, so a second
    // Escape in a row would close it unasked. The key's default prevented, no close request is
    // made. Only the top dialog's: one opened over it (its question) takes its own Escape.
    const escaped = (event: KeyboardEvent) => {
      // An Escape that ends an input method's composition is the field's.
      if (event.key !== "Escape" || event.isComposing || event.defaultPrevented || !element.open || opened.at(-1) !== element) {
        return;
      }
      event.preventDefault();
      // A held key's repeats are no new request: the first closed the question on top, the next
      // would reach the page. Its default is prevented all the same, or the browser would make
      // its own close request (a `cancel`) of the dialog now on top.
      if (event.repeat) {
        return;
      }
      if (latest.current.onCancel?.() !== false) {
        closeNow.current(element, "asked");
      }
    };
    // Any other close request (a back gesture): its `cancel`, refused while the browser lets it be.
    // One it may not refuse asks nothing: the close that follows is `forced`, whatever `onCancel`
    // would say. `cancel` does not bubble; a dialog opened over this one has its own.
    const cancelled = (event: Event) => {
      if (event.target !== element) {
        return;
      }
      if (!event.cancelable) {
        letThrough.current = false;
      } else if (latest.current.onCancel?.() === false) {
        event.preventDefault();
      } else {
        letThrough.current = true;
      }
    };
    // StrictMode runs this again on a dialog the other effect already opened, after taking it off.
    if (element.open && !opened.includes(element)) {
      opened.push(element);
    }
    element.addEventListener("close", closed);
    element.addEventListener("cancel", cancelled);
    document.addEventListener("keydown", escaped);
    return () => {
      leaveOpened(element);
      element.removeEventListener("close", closed);
      element.removeEventListener("cancel", cancelled);
      document.removeEventListener("keydown", escaped);
    };
  }, []);

  // One effect, no cleanup: StrictMode's second mount must not close a dialog it just opened.
  useEffect(() => {
    const element = ref.current;
    if (open && element && !element.open) {
      letThrough.current = false;
      finished.current = false;
      element.showModal();
      if (!opened.includes(element)) {
        opened.push(element);
      }
      // A closed dialog keeps where it was scrolled (WebKit and Chromium alike), so a reopened
      // one would show up where the last Cancel left it and jump to its top a frame later, when
      // the field the caller focuses next is revealed. Each open starts at the top, so nothing
      // moves after it opens.
      element.scrollTop = 0;
      // A page's scroller is its `Dialog.Main`, a child of the dialog.
      const main = element.querySelector<HTMLElement>(":scope > main");
      if (main) {
        main.scrollTop = 0;
      }
      // `showModal` focused the first control; a page's could be a field, whose keyboard would cover it on the phone.
      if (title.focusable) {
        document.getElementById(title.id)?.focus();
      }
    } else if (!open && element?.open) {
      closeNow.current(element, null);
    }
  }, [open, title]);

  return (
    <dialog ref={ref} aria-labelledby={labelledBy ?? title.id} {...rest} className={dialog({ size })}>
      <TitleContext value={title}>{children}</TitleContext>
    </dialog>
  );
}

/** `.dialog-form`: the dialog's content, a column 10px apart. */
function DialogForm(props: Omit<ComponentProps<"form">, "className" | "style">) {
  return <form {...props} className={form()} />;
}

/**
 * The same column as `Dialog.Form`, for a dialog that has no fields of its own: a `ConfirmDialog`
 * opened from inside another dialog's form, where a second `<form>` would nest (Ruling 17b).
 */
function DialogBody(props: Omit<ComponentProps<"div">, "className" | "style">) {
  return <div {...props} className={form()} />;
}

/** `.dialog-title`: the heading that names the dialog; `hidden` names it unseen (a page's second screen on the phone). */
export type DialogTitleProps = Omit<ComponentProps<"h2">, "className" | "style" | "id"> & {
  look?: "shown" | "hidden";
  /** `plain` (default); `accent`: cyan capitals, the boards' `.o.cy` (board 4.1). */
  tone?: "plain" | "accent";
  /** A ✕ at the title line's end that closes the dialog (board 4.1), named "Close"; none by default. */
  onClose?(): void;
};

function DialogTitle({ look = "shown", tone = "plain", onClose, ...props }: DialogTitleProps) {
  const slot = use(TitleContext);
  useLayoutEffect(() => slot?.mounted(), [slot]);
  if (!slot) {
    throw new Error("Dialog.Title is used outside a Dialog");
  }
  const title = <h2 {...props} id={slot.id} tabIndex={slot.focusable ? -1 : undefined} className={`${titleLook({ tone })} ${titleShown({ look })}`} />;
  return onClose === undefined ? (
    title
  ) : (
    <div className="flex items-center justify-between gap-3">
      {title}
      <IconButton aria-label="Close" data-action="close-dialog" icon={<CloseIcon />} onClick={onClose} />
    </div>
  );
}

/** The ✕ named Close at the line's end, for a dialog named by a heading of its own (`labelledBy`) with no `Dialog.Title`. */
function DialogClose({ onClose }: { onClose(): void }) {
  return (
    <div className="flex justify-end">
      <IconButton aria-label="Close" data-action="close-dialog" icon={<CloseIcon />} onClick={onClose} />
    </div>
  );
}

/** `.dialog-note`: a muted line that says what the dialog does; its `id` can describe a field. */
function DialogNote(props: Omit<ComponentProps<"p">, "className" | "style">) {
  return <p {...props} className={textLine({ tone: "muted" })} />;
}

/** `.dialog-error`: why the dialog's action failed, announced as an alert; hidden while empty. */
function DialogError({ children, ...rest }: Omit<ComponentProps<"p">, "className" | "style" | "role" | "hidden">) {
  const isEmpty = children === undefined || children === null || children === false || children === "";
  return (
    <p role="alert" hidden={isEmpty} {...rest} className={textLine({ tone: "danger" })}>
      {children}
    </p>
  );
}

/** `Dialog.Status`'s line: its parts on one line that wraps, 8px apart, one line tall while it says nothing. */
const statusLine = recipe({ base: "flex min-h-5 flex-wrap items-baseline gap-x-2", variants: {}, defaults: {} });

export type DialogStatusProps = Omit<ComponentProps<"p">, "className" | "style" | "role" | "aria-live"> & {
  /**
   * `read`: what Jarvis understood, its caption in the success colour and its words plain (board 4.3's
   * "Understood"); `refused`: why it is not understood, in the danger colour; `reading`: muted, while Jarvis reads.
   */
  tone: "read" | "refused" | "reading";
  /** The caption before the words, a `read` line's ("Understood"). */
  caption?: string;
};

/**
 * A line that says what Jarvis read of what the user typed (board 4.3's Understood line, its FAILS "Not a source"),
 * announced politely as it changes (`role="status"`), never as an alert: it changes while the user types.
 */
function DialogStatus({ tone, caption, children, ...rest }: DialogStatusProps) {
  return (
    <p role="status" aria-live="polite" {...rest} className={`${statusLine()} ${textLine({ tone: tone === "read" ? "plain" : tone === "refused" ? "danger" : "muted" })}`}>
      {caption === undefined ? null : <Label tone={tone === "read" ? "success" : "muted"}>{caption}</Label>}
      {children === undefined || children === null || children === "" ? null : <span>{children}</span>}
    </p>
  );
}

export type DialogSectionProps = Omit<ComponentProps<"section">, "className" | "style" | "title" | "aria-labelledby"> & {
  /** The section's name, which names it: a `.label` caption (`caption`), or a heading (`page`). */
  title: string;
  /**
   * `caption` (default): a `.label` caption over the content (a dialog's parts). `page`: a
   * screen's head (Settings' sections), a 20px heading, its `lead` and its `readOnly` note.
   */
  look?: "caption" | "page";
  /** A `page`'s heading below the wide breakpoint: `wide` hides it there, where the dialog's head bar names the screen (default); `always` shows it. */
  titleShown?: "wide" | "always";
  /** A `page`'s line under its heading: what the section is for; none by default. */
  lead?: ReactNode;
  /**
   * A `page`'s help (issue #6): more of what it holds, when Jarvis reads it, an example. A ? at its lead's end ("Help:
   * <title>") shows it at once in a popover (`Help`, issue #61); none by default (and none without a lead).
   */
  help?: string;
  /** A `page` the viewer only reads: its tag ("Read only · changed at the desktop") and the line that says why; none by default. */
  readOnly?: { tag: string; line: string } | null;
};

/**
 * A `page` section's heading, in the title's face at 20px; hidden below the breakpoint where the head
 * bar names the screen. It takes a focus by script (`tabIndex=-1`, no ring: it is no control), where a
 * press that took its button away (the Apply bar's Discard, Dismiss) leaves it.
 */
const pageHeading = recipe({
  base: "font-display text-xl leading-tight font-medium text-fg outline-none",
  variants: { shown: { always: "", wide: "max-wide:sr-only" } },
  defaults: { shown: "wide" },
});

/** A read-only section's note: its tag, then why; on the phone a gold bordered box. */
const readOnlyNote = recipe({ base: "flex flex-col items-start gap-1.5 max-wide:border max-wide:border-attention max-wide:p-3", variants: {}, defaults: {} });

/** The read-only tag: a small gold bordered word in capitals with its lock. */
const readOnlyTag = recipe({
  base: "inline-flex items-center gap-1.5 border border-attention px-2 py-0.5 font-mono text-xs tracking-widest text-attention uppercase",
  variants: {},
  defaults: {},
});

/**
 * A titled part of a dialog's column, a `section` named by its title, its content in a column 10px
 * apart. `caption` (a dialog's parts) names it with a `.label` caption. `page` (Settings'
 * sections) heads it with a 20px heading, a muted lead, and on a read-only section its tag and its
 * line (`data-part="read-only"`), before anything else, so they show without scrolling.
 */
function DialogSection({ title, look = "caption", titleShown = "wide", lead, help: helpWords, readOnly, children, ...section }: DialogSectionProps) {
  const headingId = useId();
  const hasHelp = lead !== undefined && lead !== null && helpWords !== undefined && helpWords !== "";
  return (
    <section {...section} aria-labelledby={headingId} className="flex flex-col gap-2.5">
      {look === "caption" ? (
        <Label as="p" id={headingId}>
          {title}
        </Label>
      ) : (
        <div data-part="section-head" className="flex flex-col gap-1.5">
          <h3 id={headingId} tabIndex={-1} className={pageHeading({ shown: titleShown })}>
            {title}
          </h3>
          {lead === undefined || lead === null ? null : !hasHelp ? (
            <p data-part="lead" className={textLine({ tone: "muted" })}>
              {lead}
            </p>
          ) : (
            <div className={HELP_LINE}>
              <p data-part="lead" className={textLine({ tone: "muted" })}>
                {lead}
              </p>
              <Help about={title} words={helpWords} />
            </div>
          )}
          {readOnly === undefined || readOnly === null ? null : (
            <div data-part="read-only-note" className={readOnlyNote()}>
              <span data-part="read-only-tag" className={readOnlyTag()}>
                <LockIcon />
                {readOnly.tag}
              </span>
              <p className={textLine({ tone: "attention" })} data-part="read-only">
                {readOnly.line}
              </p>
            </div>
          )}
        </div>
      )}
      {children}
    </section>
  );
}

type PartProps<Tag extends "div" | "nav" | "main"> = Omit<ComponentProps<Tag>, "className" | "style">;

/** A `page`'s head: its title and the dialog's own buttons (Close), across the top. */
function DialogHead(props: PartProps<"div">) {
  return <div {...props} className={pagePart({ part: "head" })} />;
}

/**
 * A `page`'s rail: beside the main at the wide breakpoint, scrolling by itself there. A `nav` the
 * caller names with `aria-label`; a caller whose content is a `nav` of its own (Settings'
 * `SectionNav`) gives it `role="none"`, so the rail's column is layout only and one landmark stays.
 */
function DialogNav(props: PartProps<"nav">) {
  return <nav {...props} className={pagePart({ part: "nav" })} />;
}

/** A `page`'s content (`main`): the one scroller, at its top each time the dialog opens. */
function DialogMain(props: PartProps<"main">) {
  return <main {...props} className={pagePart({ part: "main" })} />;
}

/** A `page`'s foot (the Apply bar): under the main, pinned to the column's foot below the wide breakpoint; nothing while empty. */
function DialogFoot(props: PartProps<"div">) {
  return <div {...props} className={pagePart({ part: "foot" })} />;
}

/** A `page`'s second-screen bar, in its head: Back, then the screen's heading (it wraps, never cut), a 44px row. */
const backBar = recipe({ base: "flex min-h-11 min-w-0 items-center gap-2", variants: {}, defaults: {} });

export type DialogBackProps = Omit<IconButtonProps, "icon" | "aria-label"> & {
  /** The screen's name, its heading (an `h3`) beside Back. */
  heading: string;
  /** The heading, which the caller focuses when it opens the screen (it is `tabIndex=-1`). */
  headingRef?: Ref<HTMLHeadingElement>;
};

/**
 * A `page`'s second screen below the wide breakpoint (Settings' section on the phone), in its
 * `Dialog.Head` beside Close, so it never scrolls away: Back, a bordered 44px chevron (`IconButton`,
 * named Back) that takes the caller's attributes and press, and the screen's heading in the title's face, focusable by the
 * caller (no ring: it is no control), so the focus can move to it.
 */
function DialogBack({ heading, headingRef, ...back }: DialogBackProps) {
  return (
    <div className={backBar()}>
      <IconButton {...back} aria-label="Back" icon={<BackIcon />} />
      <h3 ref={headingRef} tabIndex={-1} className={titleLook()}>
        {heading}
      </h3>
    </div>
  );
}

/**
 * The dialog's buttons, at the end of the row. `lead`: a control at the row's start, before them (board 4.1's switch
 * "Start after rating" / "Hold for my Yes"); on a phone it takes a row of its own above them.
 */
function DialogActions({ lead, children, ...props }: Omit<ComponentProps<"div">, "className" | "style"> & { lead?: ReactNode }) {
  return (
    <div {...props} className={actions({ lead: lead === undefined ? "none" : "start" })}>
      {lead === undefined ? null : <div className="mr-auto max-wide:basis-full">{lead}</div>}
      {children}
    </div>
  );
}

export const Dialog = Object.assign(DialogRoot, {
  Close: DialogClose,
  Form: DialogForm,
  Body: DialogBody,
  Title: DialogTitle,
  Note: DialogNote,
  Error: DialogError,
  Status: DialogStatus,
  Section: DialogSection,
  Actions: DialogActions,
  Head: DialogHead,
  Nav: DialogNav,
  Main: DialogMain,
  Foot: DialogFoot,
  Back: DialogBack,
});
