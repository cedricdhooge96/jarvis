import { getTasks } from "./tasks";

test("lists tasks in creation order", () => {
  const db = fakeDb([{ id: 1, title: "b" }, { id: 2, title: "a" }]);
  expect(getTasks(request({}), db).body.map((task) => task.id)).toEqual([1, 2]);
});

test("lists tasks by title", () => {
  const db = fakeDb([{ id: 1, title: "b" }, { id: 2, title: "a" }]);
  expect(getTasks(request({ order: "title" }), db).body.map((task) => task.id)).toEqual([2, 1]);
});
