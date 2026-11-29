// Who may do what to a task. Every route that changes a task asks here first.

export type User = { id: number };
export type Task = { id: number; ownerId: number; listId: number };
export type List = { id: number; admins: number[]; members: number[] };

export function canViewTask(user: User, task: Task, list: List): boolean {
  return user.id === task.ownerId || list.admins.includes(user.id) || list.members.includes(user.id);
}

export function canEditTask(user: User, task: Task, list: List): boolean {
  return user.id === task.ownerId || list.admins.includes(user.id) || list.members.includes(user.id);
}
