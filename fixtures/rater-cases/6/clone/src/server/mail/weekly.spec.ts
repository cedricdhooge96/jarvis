import { weeklyEmail } from "./weekly";

test("greets the user and says how many tasks were finished", () => {
  const db = fakeDb([{ id: 1, title: "Pay rent", done: true }, { id: 2, title: "Call the bank", done: false }]);
  const email = weeklyEmail(db, "Ada");
  expect(email).toContain("Hello Ada,");
  expect(email).toContain("You finished 1 tasks this week.");
});
