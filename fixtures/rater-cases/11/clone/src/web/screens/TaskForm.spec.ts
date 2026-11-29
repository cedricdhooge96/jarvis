import { TaskForm } from "./TaskForm";

test("the submit button reads Add", () => {
  const form = render(TaskForm({ onAdd: () => {} }));
  expect(form.getByRole("button").textContent).toBe("Add");
});
