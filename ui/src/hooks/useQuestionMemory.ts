import { useCallback, useMemo, useState } from "react";
import type { QaMark } from "../model/questionCard";

export type QuestionMemory = {
  /** A QA card's marks, test id to `{ verdict, note }`. */
  qaMarks(id: string): ReadonlyMap<string, QaMark>;
  setQaMark(id: string, testId: string, mark: QaMark): void;
  /** The test the user opened on a QA card, or null for the first unmarked one. */
  qaOpenTest(id: string): string | null;
  setQaOpenTest(id: string, testId: string | null): void;
  /** The answers the user picked on a Plan card's "You decide" points, in the card's order; null while none was picked. */
  planPicks(id: string): readonly number[] | null;
  setPlanPicks(id: string, picks: readonly number[]): void;
  /** An issue draft as the user is editing it (board 4.2's Edit), or null while untouched. */
  draftEdit(id: string): DraftEdit | null;
  /** Keeps the edit; null forgets it (a sent answer). */
  setDraftEdit(id: string, edit: DraftEdit | null): void;
  /**
   * The next steps the user left ticked on a REPORT card (board 5.6), by place, per asking (`<id>@<askedAt>`: the card
   * asked again after a write starts afresh); null while untouched (every open one ticked).
   */
  reportTicks(asking: string): readonly number[] | null;
  setReportTicks(asking: string, ticked: readonly number[]): void;
  /** Where the user left a DESIGN card (board 5.7), per asking: Approve pressed (its next steps show), Change… open, or neither (null). */
  designStage(asking: string): DesignStage | null;
  setDesignStage(asking: string, stage: DesignStage | null): void;
  /** Whether a closed Question's row is open to its card. */
  isExpanded(id: string): boolean;
  toggleExpanded(id: string): void;
};

/** A DESIGN card's stage: `approved` (Approve pressed: the next steps show, the change field closed) or `changing` (Change… open). */
export type DesignStage = "approved" | "changing";

/** An issue draft's fields as the user left them: "Done when" one line each in one text; `editing` while its fields show. */
export type DraftEdit = { title: string; body: string; doneWhen: string; editing: boolean };

const NO_MARKS: ReadonlyMap<string, QaMark> = new Map();

function toggled(set: ReadonlySet<string>, id: string): ReadonlySet<string> {
  const next = new Set(set);
  if (!next.delete(id)) {
    next.add(id);
  }
  return next;
}

/**
 * What the user did on the cards and rows, per Question id, held above them as `useDrafts`
 * holds the typed answers: a card or row that leaves the column (another Item selected) and
 * comes back finds its QA marks and notes, its open test, a Plan card's picks, an issue draft's edit, its open row as it left
 * them, a REPORT card's ticks and a DESIGN card's stage too. Nothing is stored beyond the page.
 */
export function useQuestionMemory(): QuestionMemory {
  const [marks, setMarks] = useState<ReadonlyMap<string, ReadonlyMap<string, QaMark>>>(() => new Map());
  const [openTests, setOpenTests] = useState<ReadonlyMap<string, string>>(() => new Map());
  const [picks, setPicks] = useState<ReadonlyMap<string, readonly number[]>>(() => new Map());
  const [expanded, setExpanded] = useState<ReadonlySet<string>>(() => new Set());
  const [drafts, setDrafts] = useState<ReadonlyMap<string, DraftEdit>>(() => new Map());
  const [ticks, setTicks] = useState<ReadonlyMap<string, readonly number[]>>(() => new Map());
  const [stages, setStages] = useState<ReadonlyMap<string, DesignStage>>(() => new Map());

  const setQaMark = useCallback((id: string, testId: string, mark: QaMark) => {
    setMarks((current) => new Map(current).set(id, new Map(current.get(id) ?? NO_MARKS).set(testId, mark)));
  }, []);
  const setQaOpenTest = useCallback((id: string, testId: string | null) => {
    setOpenTests((current) => {
      const next = new Map(current);
      if (testId === null) {
        next.delete(id);
      } else {
        next.set(id, testId);
      }
      return next;
    });
  }, []);
  const setPlanPicks = useCallback((id: string, chosen: readonly number[]) => setPicks((current) => new Map(current).set(id, chosen)), []);
  const setDraftEdit = useCallback((id: string, edit: DraftEdit | null) => {
    setDrafts((current) => {
      const next = new Map(current);
      if (edit === null) {
        next.delete(id);
      } else {
        next.set(id, edit);
      }
      return next;
    });
  }, []);
  const toggleExpanded = useCallback((id: string) => setExpanded((current) => toggled(current, id)), []);
  const setReportTicks = useCallback((id: string, ticked: readonly number[]) => setTicks((current) => new Map(current).set(id, ticked)), []);
  const setDesignStage = useCallback((asking: string, stage: DesignStage | null) => {
    setStages((current) => {
      const next = new Map(current);
      if (stage === null) {
        next.delete(asking);
      } else {
        next.set(asking, stage);
      }
      return next;
    });
  }, []);

  return useMemo(
    () => ({
      qaMarks: (id: string) => marks.get(id) ?? NO_MARKS,
      setQaMark,
      qaOpenTest: (id: string) => openTests.get(id) ?? null,
      setQaOpenTest,
      planPicks: (id: string) => picks.get(id) ?? null,
      setPlanPicks,
      draftEdit: (id: string) => drafts.get(id) ?? null,
      setDraftEdit,
      reportTicks: (id: string) => ticks.get(id) ?? null,
      setReportTicks,
      designStage: (asking: string) => stages.get(asking) ?? null,
      setDesignStage,
      isExpanded: (id: string) => expanded.has(id),
      toggleExpanded,
    }),
    [marks, openTests, picks, drafts, ticks, stages, expanded, setQaMark, setQaOpenTest, setPlanPicks, setDraftEdit, setReportTicks, setDesignStage, toggleExpanded],
  );
}
