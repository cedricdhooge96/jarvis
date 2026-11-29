export function getSettings(req: Request, db: Db): Response {
  const row = db.get("SELECT weekly_email, weekly_hour FROM users WHERE id = ?", req.user.id);
  return json({ weeklyEmail: row.weekly_email === 1, weeklyHour: row.weekly_hour });
}

export function patchSettings(req: Request, db: Db): Response {
  const { weeklyEmail, weeklyHour } = req.body;
  if (typeof weeklyEmail !== "boolean" || !Number.isInteger(weeklyHour)) {
    return status(400);
  }
  db.run("UPDATE users SET weekly_email = ?, weekly_hour = ? WHERE id = ?", weeklyEmail, weeklyHour, req.user.id);
  return json({ weeklyEmail, weeklyHour });
}
