import { listTasks } from "../store/tasks";

export function getTasks(req: Request, db: Db): Response {
  return json(listTasks(db));
}
