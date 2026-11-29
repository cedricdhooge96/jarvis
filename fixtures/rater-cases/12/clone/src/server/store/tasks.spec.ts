import { addTask, listTasks } from "./tasks";

test("a new task keeps its owner as written", () => {
  const db = migratedDb();
  addTask(db, "Pay rent", "Ada Moss <ada@example.com>");
  expect(listTasks(db).map((task) => task.owner)).toEqual(["Ada Moss <ada@example.com>"]);
});
