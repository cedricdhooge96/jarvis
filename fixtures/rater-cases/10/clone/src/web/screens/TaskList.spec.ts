import { TaskList } from "./TaskList";

test("lists each task's title", () => {
  const tasks = [
    { id: 1, title: "Pay rent", due: null },
    { id: 2, title: "Call the bank", due: null },
  ];
  const items = render(TaskList({ tasks })).getAllByRole("listitem");
  expect(items.map((item) => item.textContent?.trim())).toEqual(["Pay rent", "Call the bank"]);
});
