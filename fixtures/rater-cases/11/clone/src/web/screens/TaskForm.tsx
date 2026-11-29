export function TaskForm({ onAdd }: { onAdd: (title: string) => void }) {
  return (
    <form
      onSubmit={(event) => {
        event.preventDefault();
        const title = new FormData(event.currentTarget).get("title");
        onAdd(String(title));
      }}
    >
      <input name="title" placeholder="What needs doing?" />
      <button type="submit">Add</button>
    </form>
  );
}
