import { expect, test } from "vitest";
import type { ItemId } from "../protocol/generated/ItemId";
import { ratingInFlight, startInFlight } from "./starting";

const ID = "acme-demo-7" as ItemId;

// D7, Ruling R14: the HUD reads the engine's fact, never a Worker's job id or a missing host.
test.each<[string, Parameters<typeof startInFlight>[0], boolean]>([
  ["the engine says its start is in flight", { [ID]: { startInFlight: true } }, true],
  ["the engine says it is not", { [ID]: { startInFlight: false } }, false],
  ["the snapshot has no view of the Item", {}, false],
  ["no views at all", undefined, false],
])("%s", (_case, views, expected) => {
  expect(startInFlight(views, ID)).toBe(expected);
});

// Board 4.5, Ruling R48: RATING… reads the engine's fact alone; absent (serde's default) is false.
test.each<[string, Parameters<typeof ratingInFlight>[0], boolean]>([
  ["the engine says its rating is in flight", { [ID]: { ratingInFlight: true } }, true],
  ["the engine says it is not", { [ID]: { ratingInFlight: false } }, false],
  ["the view leaves it out", { [ID]: {} }, false],
  ["no views at all", undefined, false],
])("rating: %s", (_case, views, expected) => {
  expect(ratingInFlight(views, ID)).toBe(expected);
});
