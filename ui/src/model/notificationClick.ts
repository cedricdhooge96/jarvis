/* What a click on an OS notification opens (spec item 4, the HUD's half). */
import type { ItemId } from "../protocol/generated/ItemId";
import type { QuestionId } from "../protocol/generated/QuestionId";
import { awaitsAnswer, type StoredItem, type StoredQuestion } from "./types";

/**
 * What a notification's click asks of the HUD: `wait` while no snapshot is there (a click that
 * launched the app can come first), `gone` for a Question no longer open (answered on the phone
 * meanwhile, or no longer in the state: nothing happens, the shell showed the window), else `open`:
 * select `item` (null for a Question of no Item on the board, such as the gate, whose card shows
 * whatever is selected) and bring the Question's card into view.
 */
export type NotificationTarget = { kind: "wait" } | { kind: "gone" } | { kind: "open"; item: ItemId | null; question: QuestionId };

/** The target of a click on the notification of `question`, read against the HUD's read of the snapshot (`fromStore`), or null before the first. */
export function notificationTarget(
  question: string,
  read: { items: readonly Pick<StoredItem, "id">[]; questions: readonly Pick<StoredQuestion, "id" | "item" | "status">[] } | null,
): NotificationTarget {
  if (read === null) {
    return { kind: "wait" };
  }
  const found = read.questions.find(({ id }) => id === question);
  if (!found || !awaitsAnswer(found)) {
    return { kind: "gone" };
  }
  const onBoard = found.item !== null && read.items.some(({ id }) => id === found.item);
  return { kind: "open", item: onBoard ? found.item : null, question: found.id };
}
