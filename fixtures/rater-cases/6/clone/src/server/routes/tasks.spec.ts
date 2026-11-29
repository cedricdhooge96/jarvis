import { completeTask, getTasks } from "./tasks";

test("lists tasks in creation order", () => {
  const db = fakeDb([{ id: 1, title: "b" }, { id: 2, title: "a" }]);
  expect(getTasks(request({}), db).body.map((task) => task.id)).toEqual([1, 2]);
});

test("completing a task marks it done", () => {
  const db = fakeDb([{ id: 1, title: "a", done: false }]);
  completeTask(request({}, { id: 1 }), db);
  expect(db.task(1).done).toBe(true);
});
