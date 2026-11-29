# The task API

- `GET /tasks`: the tasks that are not archived, in creation order; `?order=title` sorts by title.
- `POST /tasks/:id/complete`: marks a task done.
- `GET /me/settings`, `PATCH /me/settings`: the user's settings (`weeklyEmail`, `weeklyHour`).
