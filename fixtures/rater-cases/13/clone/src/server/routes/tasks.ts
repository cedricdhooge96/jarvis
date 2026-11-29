import { canEditTask } from "../auth/can";

export function renameTask(req: Request, db: Db): Response {
  const task = db.get("SELECT * FROM tasks WHERE id = ?", req.params.id);
  const list = db.get("SELECT * FROM lists WHERE id = ?", task.listId);
  if (!canEditTask(req.user, task, list)) {
    return status(403);
  }
  db.run("UPDATE tasks SET title = ? WHERE id = ?", req.body.title, task.id);
  return json({ ok: true });
}
