import { useEffect, useId, useRef, useState, type RefObject } from "react";
import { READ_ONLY_LINE } from "../model/ties";
import type { RepoChoice } from "../protocol/generated/RepoChoice";
import { errorText, replyError, type Send } from "./send";
import { Button } from "./ui/Button";
import { Dialog } from "./ui/Dialog";
import { TextField } from "./ui/TextField";
import { TickList } from "./ui/TickList";
import { Cluster } from "./ui/Stack";

export type PickFromGithubProps = {
  open: boolean;
  send: Send;
  /** Add: the repositories the user ticked, in the list's order. */
  onPick(repos: readonly string[]): void;
  onClose(): void;
  returnFocus: RefObject<HTMLElement | null>;
};

const isChoice = (value: unknown): value is RepoChoice =>
  typeof value === "object" && value !== null && "repo" in value && typeof value.repo === "string" && "push" in value && typeof value.push === "boolean" && "private" in value && typeof value.private === "boolean";

/** A choice's words: its name, then "private", then the read-only line where the user may not push (D13). */
function choiceWords({ repo, push, private: secret }: RepoChoice): string {
  return [repo, ...(secret ? ["private"] : []), ...(push ? [] : [READ_ONLY_LINE])].join(" · ");
}

/** What the list holds: being read, the engine's answer, or why it was refused. */
type Listed = { kind: "reading" } | { kind: "listed"; choices: RepoChoice[] } | { kind: "refused"; why: string };

/**
 * Pick from GitHub (board 3.4's "the repositories you can push to"; C10): a dialog over `github.repos` (desktop only,
 * P5-C2). It reads the list once it opens, and again for a Search, shows the engine's answer in its order (newest
 * push first, at most 100), each a row to tick, none ticked by itself (P5-R11), and Add hands the ticked ones to the
 * screen, where each is a ticked row. Nothing connects here: Continue on the screen does.
 */
export function PickFromGithub({ open, send, onPick, onClose, returnFocus }: PickFromGithubProps) {
  const reqPrefix = useId();
  const reads = useRef(0);
  const [query, setQuery] = useState("");
  // What the list was asked for: each Search is a new ask, so the same words read again.
  const [asked, setAsked] = useState<{ query: string | null }>({ query: null });
  const [answer, setAnswer] = useState<{ for: { query: string | null }; listed: Listed } | null>(null);
  const [ticked, setTicked] = useState<ReadonlySet<string>>(new Set());

  useEffect(() => {
    if (!open) {
      return;
    }
    reads.current += 1;
    const mine = reads.current;
    // An older read that lands late changes nothing.
    const show = (listed: Listed) => mine === reads.current && setAnswer({ for: asked, listed });
    send({ type: "github.repos", req: `${reqPrefix}-${mine}`, query: asked.query }).then(
      (reply) => show(reply.ok ? { kind: "listed", choices: Array.isArray(reply.result) ? reply.result.filter(isChoice) : [] } : { kind: "refused", why: replyError(reply) }),
      (error: unknown) => show({ kind: "refused", why: errorText(error) }),
    );
  }, [open, asked, send, reqPrefix]);

  const listed: Listed = answer !== null && answer.for === asked ? answer.listed : { kind: "reading" };
  // Any close (Cancel, the ✕, Escape) drops the ticks: the next open starts with none ticked (P5-R11).
  const close = () => {
    setTicked(new Set());
    onClose();
  };

  const choices = listed.kind === "listed" ? listed.choices : [];
  const picks = choices.filter((choice) => ticked.has(choice.repo)).map((choice) => choice.repo);

  return (
    <Dialog open={open} onClose={close} returnFocus={returnFocus} data-part="pick-from-github">
      <Dialog.Form
        onSubmit={(event) => {
          event.preventDefault();
          setAsked({ query: query.trim() === "" ? null : query.trim() });
        }}
      >
        <Dialog.Title onClose={close}>Pick from GitHub</Dialog.Title>
        <Dialog.Note>Your repositories, newest push first.</Dialog.Note>
        <Cluster>
          <TextField label="Search your repositories" labelLook="hidden" placeholder="Search your repositories" value={query} onChange={(event) => setQuery(event.target.value)} />
          <Button type="submit" data-action="search-repositories">
            Search
          </Button>
        </Cluster>
        {listed.kind === "reading" ? (
          <Dialog.Note>Reading your repositories…</Dialog.Note>
        ) : listed.kind === "refused" ? null : choices.length === 0 ? (
          <Dialog.Note>No repository matches.</Dialog.Note>
        ) : (
          <TickList
            label="Your repositories"
            data-part="github-repos"
            items={choices.map((choice) => ({ value: choice.repo, label: choiceWords(choice) }))}
            values={ticked}
            onToggle={(repo, on) => setTicked((was) => (on ? new Set([...was, repo]) : new Set([...was].filter((each) => each !== repo))))}
          />
        )}
        <Dialog.Error data-part="github-repos-error">{listed.kind === "refused" ? listed.why : ""}</Dialog.Error>
        <Dialog.Actions>
          <Button variant="dim" data-action="close-dialog" onClick={close}>
            Cancel
          </Button>
          <Button
            variant="primary"
            data-action="add-picked"
            disabled={picks.length === 0}
            onClick={() => {
              onPick(picks);
              setTicked(new Set());
              onClose();
            }}
          >
            {picks.length === 0 ? "Add" : `Add ${picks.length}`}
          </Button>
        </Dialog.Actions>
      </Dialog.Form>
    </Dialog>
  );
}
