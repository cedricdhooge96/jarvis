Draft a GitHub issue for the repository {repo} from the user's words. You run in its clone and you are read-only: read its files when they help you name the change, and change nothing; run no command, install nothing. The user's words:

{words}

Answer with one JSON object of the schema you are given. Its keys:

- `title`: the issue's title, one line of at most 80 characters, in the imperative ("Add a CSV export to the report page").
- `what`: what the change is and why, in two to five plain sentences.
- `doneWhen`: one to five checks a reviewer can see once the change is done, each one short sentence.

Use only what the words and the files say: add no work the user did not ask for, and keep the user's names for things.
