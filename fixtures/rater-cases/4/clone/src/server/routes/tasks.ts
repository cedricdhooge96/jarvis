import { listTasks, type Order } from "../store/tasks";

export function getTasks(req: Request, db: Db): Response {
  const order: Order = req.query.order === "title" ? "title" : "created";
  return json(listTasks(db, order));
}

export function completeTask(req: Request, db: Db): Response {
  db.run("UPDATE tasks SET done = 1 WHERE id = ?", req.params.id);
  return json({ ok: true });
}
