Fill the gaps in the setup of the repository {repo}: how Jarvis checks a change and starts its dev server. You run in its clone and you are read-only: read its files (the README, the package scripts, the CI workflows, the compose and container files) and change nothing; run no command, install nothing, start no server. The engine read the repository's files already; what it found, and the folders of the parts that have no dev server yet, as one JSON line:

{facts}

Answer with one JSON object of the schema you are given. Its keys:

{gaps}

A command is one line of words that runs with no shell from the repository's root: no quote, and none of `;` `&` `|` `<` `>` `` ` `` `$` `(` `)`. A port is the one the server listens on when it starts with no other setting. Name only what the files show: when they do not, answer null or `[]`, as a guess is worse than nothing.
