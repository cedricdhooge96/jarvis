import { canEditTask, canViewTask } from "./can";

const list = { id: 7, admins: [1], members: [2] };
const task = { id: 70, ownerId: 3, listId: 7 };

test("the owner and an admin may edit a task", () => {
  expect(canEditTask({ id: 3 }, task, list)).toBe(true);
  expect(canEditTask({ id: 1 }, task, list)).toBe(true);
});

test("a member may view a task", () => {
  expect(canViewTask({ id: 2 }, task, list)).toBe(true);
});

test("a stranger may neither view nor edit a task", () => {
  expect(canViewTask({ id: 9 }, task, list)).toBe(false);
  expect(canEditTask({ id: 9 }, task, list)).toBe(false);
});
