/* What the engine has in flight for an Item: a start whose agent's row has not shown yet (D7, Ruling R14), and a rating
 * whose answer has not landed (board 4.5, Ruling R48). */
import type { ItemId } from "../protocol/generated/ItemId";
import type { ItemView } from "../protocol/generated/ItemView";
import type { StoredItem } from "./types";

/**
 * Whether Item `id`'s start is in flight: the engine's own fact, `itemViews[id].startInFlight` (P3 Task 7, Ruling R14).
 * The engine sets it while the Item's Worker is `working` and its start is sent (it names the machine then, `Worker.host`)
 * but its row has not shown, and not while the pause holds the start. The HUD's one reader of it: STARTING, MACHINE
 * DOWN · STARTING, the "starting a worker" line, and the Item panel that hides Retry and Stop the agent meanwhile. An
 * Item the snapshot has no view of is not starting.
 */
export function startInFlight(itemViews: Partial<Record<ItemId, Pick<ItemView, "startInFlight">>> | undefined, id: ItemId): boolean {
  return itemViews?.[id]?.startInFlight === true;
}

/**
 * Whether Item `id`'s rating is in flight: the engine's own fact, `itemViews[id].ratingInFlight` (board 4.5, Ruling
 * R48; `carry::rating_in_flight`): sent and not answered, so false while it is parked, under an unanswered or Not now
 * rate card, after a failed rating and while the pause or the usage rules hold it. The cell's TODO · RATING… reads it;
 * absent (serde's default) is false.
 */
export function ratingInFlight(itemViews: Partial<Record<ItemId, Pick<ItemView, "ratingInFlight">>> | undefined, id: ItemId): boolean {
  return itemViews?.[id]?.ratingInFlight === true;
}

/**
 * Item `id`'s agent session as the engine last read it (issue #102): `itemViews[id].session`, `busy` while a turn runs and
 * `idle` while none does, to spread on its stored Item. None when the engine did not read it: the HUD then goes by the
 * Worker's stored state.
 */
/** Item `id`'s newest PR read as the engine last made it (issue #128): `itemViews[id].prRead`, to spread on its stored Item. */
export function prReadOf(itemViews: Partial<Record<ItemId, Pick<ItemView, "prRead">>> | undefined, id: ItemId): Pick<StoredItem, "prRead"> {
  const prRead = itemViews?.[id]?.prRead;
  return prRead === undefined ? {} : { prRead };
}

/** Item `id`'s review facts as the engine derived them (the Review desk): `itemViews[id].review`, to spread on its stored Item. */
export function reviewOf(itemViews: Partial<Record<ItemId, Pick<ItemView, "review">>> | undefined, id: ItemId): Pick<StoredItem, "review"> {
  const review = itemViews?.[id]?.review;
  return review === undefined ? {} : { review };
}

export function sessionOf(itemViews: Partial<Record<ItemId, Pick<ItemView, "session">>> | undefined, id: ItemId): Pick<StoredItem, "session"> {
  const session = itemViews?.[id]?.session;
  return session === undefined ? {} : { session };
}
