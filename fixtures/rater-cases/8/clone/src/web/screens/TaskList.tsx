import { formatDue } from "../format/date";
import type { Task } from "../../server/store/tasks";

export function TaskList({ tasks }: { tasks: Task[] }) {
  if (tasks.length === 0) {
    return <p className="empty">Not tasks yet.</p>;
  }
  return (
    <ul>
      {tasks.map((task) => (
        <li key={task.id}>
          {task.title} {task.due ? formatDue(task.due) : ""}
        </li>
      ))}
    </ul>
  );
}
