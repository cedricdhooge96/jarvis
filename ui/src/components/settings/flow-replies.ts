/**
 * Example answers of the engine to the flow requests (`flow.preview`, `flows.history`, `flows.compare`,
 * `flows.restore`, `flows.export`, `flows.import`, `flows.save`), for the tests that render them (user-flow P6 Task 1,
 * Ruling P5-R43). The fake engine restates no flow rule, so a test sets the reply it reads with
 * `FixtureTransport.setReply` (or `setFlowsSave`). Test data only: the HUD never imports this module.
 *
 * These values are examples in the wire's types (each `satisfies` its generated result type), written once from the
 * answers the old TS fake gave. They are not checked against the engine: the engine's tests pin each rule:
 * - preview: `flow::verdicts` (`engine/tests/run_flows.rs`, `domain/rules/tests/flow_steps.rs`);
 * - history and compare: `domain/flow_history.rs`;
 * - export and import: `domain/flow_file.rs`, `domain/rules/tests/flow_file.rs`;
 * - restore: `domain/rules/tests/flow_file.rs`, `engine/tests/serve.rs`;
 * - save: `work/flow_file.rs`, `engine/tests/serve.rs`.
 * A full prompt's reply (`prompt.get`, `PromptView`) is written in its test, its texts from `engine/prompts/`.
 */
import type { FlowChange } from "../../protocol/generated/FlowChange";
import type { FlowPreview } from "../../protocol/generated/FlowPreview";
import type { FlowsChange } from "../../protocol/generated/FlowsChange";
import type { FlowsExport } from "../../protocol/generated/FlowsExport";
import type { FlowsImport } from "../../protocol/generated/FlowsImport";
import type { FlowsSaved } from "../../protocol/generated/FlowsSaved";
import type { FlowVersion } from "../../protocol/generated/FlowVersion";

/** Feature with the own step Audit after Implement (7a) on #102 Add CSV export: no rating yet, no dev server. */
export const PREVIEW_AUDIT_ON_102 = {
  "needsYou": [
    "Start",
    "Merge"
  ],
  "rows": [
    {
      "key": "issue",
      "name": "Read or create the issue",
      "number": "1",
      "verdict": {
        "kind": "runs"
      }
    },
    {
      "key": "rate",
      "name": "Rate and ask",
      "number": "2",
      "verdict": {
        "kind": "runs"
      }
    },
    {
      "key": "start",
      "name": "Start",
      "number": "3",
      "verdict": {
        "kind": "asksYou",
        "why": "you start it"
      }
    },
    {
      "key": "claim",
      "name": "Claim on the board",
      "number": "4",
      "verdict": {
        "kind": "runs"
      }
    },
    {
      "key": "design",
      "name": "Design proposals",
      "number": "4b",
      "verdict": {
        "kind": "skipped",
        "why": "switched off"
      }
    },
    {
      "key": "plan",
      "name": "Plan",
      "number": "5",
      "verdict": {
        "kind": "dependsOn",
        "why": "the rating: runs when the rating asks for a plan"
      }
    },
    {
      "key": "workspace",
      "name": "Set up the workspace",
      "number": "6",
      "verdict": {
        "kind": "runs"
      }
    },
    {
      "key": "implement",
      "name": "Implement, tests first",
      "number": "7",
      "verdict": {
        "kind": "runs"
      }
    },
    {
      "key": "o1",
      "name": "Audit",
      "number": "7a",
      "verdict": {
        "kind": "runs"
      }
    },
    {
      "key": "checks",
      "name": "Checks",
      "number": "8",
      "verdict": {
        "kind": "runs"
      }
    },
    {
      "key": "review",
      "name": "Review",
      "number": "9",
      "verdict": {
        "kind": "runs"
      }
    },
    {
      "key": "qa",
      "name": "Manual QA",
      "number": "10",
      "verdict": {
        "kind": "skipped",
        "why": "no dev server"
      }
    },
    {
      "key": "publish",
      "name": "Open the PR",
      "number": "11",
      "verdict": {
        "kind": "runs"
      }
    },
    {
      "key": "follow",
      "name": "Follow CI and reviews",
      "number": "12",
      "verdict": {
        "kind": "runs"
      }
    },
    {
      "key": "merge",
      "name": "Merge",
      "number": "13",
      "verdict": {
        "kind": "asksYou",
        "why": "your Yes"
      }
    },
    {
      "key": "afterMerge",
      "name": "After the merge",
      "number": "14",
      "verdict": {
        "kind": "runs"
      }
    },
    {
      "key": "cleanUp",
      "name": "Clean up",
      "number": "15",
      "verdict": {
        "kind": "runs"
      }
    }
  ],
  "title": "#102 Add CSV export"
} satisfies FlowPreview;

/** Feature whose Claim on the board asks the user, on #102: three moments need you. */
export const PREVIEW_CLAIM_ASKS_102 = {
  "needsYou": [
    "Start",
    "Claim on the board",
    "Merge"
  ],
  "rows": [
    {
      "key": "issue",
      "name": "Read or create the issue",
      "number": "1",
      "verdict": {
        "kind": "runs"
      }
    },
    {
      "key": "rate",
      "name": "Rate and ask",
      "number": "2",
      "verdict": {
        "kind": "runs"
      }
    },
    {
      "key": "start",
      "name": "Start",
      "number": "3",
      "verdict": {
        "kind": "asksYou",
        "why": "you start it"
      }
    },
    {
      "key": "claim",
      "name": "Claim on the board",
      "number": "4",
      "verdict": {
        "kind": "asksYou",
        "why": "confirm before it runs"
      }
    },
    {
      "key": "design",
      "name": "Design proposals",
      "number": "4b",
      "verdict": {
        "kind": "skipped",
        "why": "switched off"
      }
    },
    {
      "key": "plan",
      "name": "Plan",
      "number": "5",
      "verdict": {
        "kind": "dependsOn",
        "why": "the rating: runs when the rating asks for a plan"
      }
    },
    {
      "key": "workspace",
      "name": "Set up the workspace",
      "number": "6",
      "verdict": {
        "kind": "runs"
      }
    },
    {
      "key": "implement",
      "name": "Implement, tests first",
      "number": "7",
      "verdict": {
        "kind": "runs"
      }
    },
    {
      "key": "checks",
      "name": "Checks",
      "number": "8",
      "verdict": {
        "kind": "runs"
      }
    },
    {
      "key": "review",
      "name": "Review",
      "number": "9",
      "verdict": {
        "kind": "runs"
      }
    },
    {
      "key": "qa",
      "name": "Manual QA",
      "number": "10",
      "verdict": {
        "kind": "skipped",
        "why": "no dev server"
      }
    },
    {
      "key": "publish",
      "name": "Open the PR",
      "number": "11",
      "verdict": {
        "kind": "runs"
      }
    },
    {
      "key": "follow",
      "name": "Follow CI and reviews",
      "number": "12",
      "verdict": {
        "kind": "runs"
      }
    },
    {
      "key": "merge",
      "name": "Merge",
      "number": "13",
      "verdict": {
        "kind": "asksYou",
        "why": "your Yes"
      }
    },
    {
      "key": "afterMerge",
      "name": "After the merge",
      "number": "14",
      "verdict": {
        "kind": "runs"
      }
    },
    {
      "key": "cleanUp",
      "name": "Clean up",
      "number": "15",
      "verdict": {
        "kind": "runs"
      }
    }
  ],
  "title": "#102 Add CSV export"
} satisfies FlowPreview;

/** Feature against the built-in flow: Checks retry, Manual QA off. */
export const COMPARE_RETRY_QA_OFF = [
  {
    "from": "stop",
    "key": "feature.checks.ifFails",
    "step": "checks",
    "to": "retry"
  },
  {
    "from": "on",
    "key": "feature.qa.on",
    "step": "qa",
    "to": "off"
  }
] satisfies FlowChange[];

/** Two saved versions, newest first: Checks retry (now), then Manual QA off with an Implement prompt. */
export const HISTORY_PROMPTED_THEN_RETRY = [
  {
    "at": "2026-11-18T10:30:00.000Z",
    "by": "desktop",
    "changes": [
      {
        "from": "set",
        "key": "feature.implement.prompt",
        "step": "implement",
        "to": null
      },
      {
        "from": "stop",
        "key": "feature.checks.ifFails",
        "step": "checks",
        "to": "retry"
      }
    ],
    "doc": "1794997800000-flows-site"
  },
  {
    "at": "2026-11-18T09:30:00.000Z",
    "by": "desktop",
    "changes": [
      {
        "from": null,
        "key": "feature.implement.prompt",
        "step": "implement",
        "to": "set"
      },
      {
        "from": "on",
        "key": "feature.qa.on",
        "step": "qa",
        "to": "off"
      }
    ],
    "doc": "1794994200000-flows-site"
  }
] satisfies FlowVersion[];

/** The change from now back to the version with the Implement prompt. */
export const RESTORE_PROMPTED = {
  "changes": [
    {
      "from": null,
      "key": "feature.implement.prompt",
      "step": "implement",
      "to": "set"
    },
    {
      "from": "retry",
      "key": "feature.checks.ifFails",
      "step": "checks",
      "to": "stop"
    }
  ],
  "leftOut": [],
  "newCommands": [
    "prompt of Implement, tests first"
  ]
} satisfies FlowsChange;

/** Two saved versions, newest first: Checks retry (now), then Manual QA off. */
export const HISTORY_QA_OFF_THEN_RETRY = [
  {
    "at": "2026-11-18T10:30:00.000Z",
    "by": "desktop",
    "changes": [
      {
        "from": "stop",
        "key": "feature.checks.ifFails",
        "step": "checks",
        "to": "retry"
      }
    ],
    "doc": "1794997800000-flows-site"
  },
  {
    "at": "2026-11-18T09:30:00.000Z",
    "by": "desktop",
    "changes": [
      {
        "from": "on",
        "key": "feature.qa.on",
        "step": "qa",
        "to": "off"
      }
    ],
    "doc": "1794994200000-flows-site"
  }
] satisfies FlowVersion[];

/** The change from now back to the version with Manual QA off. */
export const RESTORE_QA_OFF = {
  "changes": [
    {
      "from": "retry",
      "key": "feature.checks.ifFails",
      "step": "checks",
      "to": "stop"
    }
  ],
  "leftOut": [],
  "newCommands": []
} satisfies FlowsChange;

/** acme/site's own layer as a flow file: Manual QA off. */
export const EXPORT_QA_OFF = {
  "text": "{\n  \"jarvis\": 1,\n  \"flows\": {\n    \"feature\": {\n      \"steps\": {\n        \"qa\": {\n          \"on\": false\n        }\n      }\n    }\n  }\n}\n"
} satisfies FlowsExport;

/** A flow file with no flow: the repository sets nothing of its own. */
export const EXPORT_NO_FLOWS = {
  "text": "{\n  \"jarvis\": 1,\n  \"flows\": {}\n}\n"
} satisfies FlowsExport;

/** acme/site's own layer as a flow file after an Apply: Manual QA on. */
export const EXPORT_QA_ON = {
  "text": "{\n  \"jarvis\": 1,\n  \"flows\": {\n    \"feature\": {\n      \"steps\": {\n        \"qa\": {\n          \"on\": true\n        }\n      }\n    }\n  }\n}\n"
} satisfies FlowsExport;

/** A pasted file with an allow list: refused at its line. */
export const IMPORT_ALLOW_LIST_REFUSED = {
  "line": 3,
  "why": "\"allowList\": a flow file holds no permission or allow list"
} satisfies FlowsImport;

/** A pasted file that adds the own command Audit after Implement. */
export const IMPORT_AUDIT = {
  "changes": [
    {
      "from": null,
      "key": "feature.own",
      "step": "o1",
      "to": "Command · pnpm audit --prod after Implement"
    }
  ],
  "layer": {
    "deleted": [],
    "flows": {
      "feature": {
        "kind": null,
        "name": null,
        "own": [
          {
            "id": "o1",
            "kind": {
              "command": "pnpm audit --prod",
              "kind": "command"
            },
            "name": "Audit",
            "point": "afterImplement",
            "settings": {
              "decides": "automatic",
              "ifFails": "stop",
              "instructions": null,
              "model": null,
              "on": true,
              "options": {
                "kind": "none"
              },
              "prompt": null,
              "runWhen": {
                "kind": "always"
              }
            }
          }
        ],
        "steps": {}
      }
    },
    "labelRules": null,
    "shared": null
  },
  "leftOut": [],
  "newCommands": [
    "pnpm audit --prod"
  ]
} satisfies FlowsImport;

/** A pasted file whose flow has the id of the user flow Docs only with another kind: left out and named. */
export const IMPORT_LEFT_OUT = {
  "changes": [],
  "layer": {
    "deleted": [],
    "flows": {
      "fdocs": {
        "kind": "code",
        "name": "Docs only",
        "own": null,
        "steps": {}
      }
    },
    "labelRules": null,
    "shared": null
  },
  "leftOut": [
    "Spikes in the file has the id of your flow Docs only, with another kind"
  ],
  "newCommands": []
} satisfies FlowsImport;

/** A pasted file that sets no full prompt: the prompts set here stay, Your instructions go. */
export const IMPORT_KEEPS_PROMPTS = {
  "changes": [
    {
      "from": "Use the rules in docs/clean-code.md.",
      "key": "feature.implement.instructions",
      "step": "implement",
      "to": null
    },
    {
      "from": "set",
      "key": "feature.implement.prompt",
      "step": "implement",
      "to": null
    },
    {
      "from": null,
      "key": "feature.own",
      "step": "o1",
      "to": "Command · pnpm audit --prod after Implement"
    },
    {
      "from": "critical",
      "key": "feature.review.options.blocksOn",
      "step": "review",
      "to": "critical, important"
    },
    {
      "from": "claude c3",
      "key": "feature.review.options.reviewers",
      "step": "review",
      "to": "claude"
    }
  ],
  "layer": {
    "deleted": [],
    "flows": {
      "feature": {
        "kind": null,
        "name": null,
        "own": [
          {
            "id": "o1",
            "kind": {
              "command": "pnpm audit --prod",
              "kind": "command"
            },
            "name": "Audit",
            "point": "afterImplement",
            "settings": {
              "decides": "automatic",
              "ifFails": "stop",
              "instructions": null,
              "model": null,
              "on": true,
              "options": {
                "kind": "none"
              },
              "prompt": null,
              "runWhen": {
                "kind": "always"
              }
            }
          }
        ],
        "steps": {}
      }
    },
    "labelRules": null,
    "shared": null
  },
  "leftOut": [],
  "newCommands": [
    "prompt of Implement, tests first",
    "Implement, tests first: instructions",
    "pnpm audit --prod"
  ]
} satisfies FlowsImport;

/** Save to the repository: PR #57 from jarvis/flows-<12 hex>. */
export const SAVED_PR_57 = {
  "branch": "jarvis/flows-006cb2f3e6df",
  "held": [],
  "number": 57,
  "url": "https://github.com/acme/site/pull/57"
} satisfies FlowsSaved;

/** Parity's acme/site Feature (own step Audit) on #102 Add CSV export. */
export const PARITY_PREVIEW_102 = {
  "title": "#102 Add CSV export",
  "rows": [
    {
      "key": "issue",
      "number": "1",
      "name": "Read or create the issue",
      "verdict": {
        "kind": "runs"
      }
    },
    {
      "key": "rate",
      "number": "2",
      "name": "Rate and ask",
      "verdict": {
        "kind": "runs"
      }
    },
    {
      "key": "start",
      "number": "3",
      "name": "Start",
      "verdict": {
        "kind": "asksYou",
        "why": "you start it"
      }
    },
    {
      "key": "claim",
      "number": "4",
      "name": "Claim on the board",
      "verdict": {
        "kind": "runs"
      }
    },
    {
      "key": "design",
      "number": "4b",
      "name": "Design proposals",
      "verdict": {
        "kind": "skipped",
        "why": "switched off"
      }
    },
    {
      "key": "plan",
      "number": "5",
      "name": "Plan",
      "verdict": {
        "kind": "dependsOn",
        "why": "the rating: runs when the rating asks for a plan"
      }
    },
    {
      "key": "workspace",
      "number": "6",
      "name": "Set up the workspace",
      "verdict": {
        "kind": "runs"
      }
    },
    {
      "key": "implement",
      "number": "7",
      "name": "Implement, tests first",
      "verdict": {
        "kind": "runs"
      }
    },
    {
      "key": "o1",
      "number": "7a",
      "name": "Audit",
      "verdict": {
        "kind": "runs"
      }
    },
    {
      "key": "checks",
      "number": "8",
      "name": "Checks",
      "verdict": {
        "kind": "runs"
      }
    },
    {
      "key": "review",
      "number": "9",
      "name": "Review",
      "verdict": {
        "kind": "runs"
      }
    },
    {
      "key": "qa",
      "number": "10",
      "name": "Manual QA",
      "verdict": {
        "kind": "asksYou",
        "why": "test it by hand"
      }
    },
    {
      "key": "publish",
      "number": "11",
      "name": "Open the PR",
      "verdict": {
        "kind": "runs"
      }
    },
    {
      "key": "follow",
      "number": "12",
      "name": "Follow CI and reviews",
      "verdict": {
        "kind": "runs"
      }
    },
    {
      "key": "merge",
      "number": "13",
      "name": "Merge",
      "verdict": {
        "kind": "asksYou",
        "why": "your Yes"
      }
    },
    {
      "key": "afterMerge",
      "number": "14",
      "name": "After the merge",
      "verdict": {
        "kind": "runs"
      }
    },
    {
      "key": "cleanUp",
      "number": "15",
      "name": "Clean up",
      "verdict": {
        "kind": "runs"
      }
    }
  ],
  "needsYou": [
    "Start",
    "Manual QA",
    "Merge"
  ]
} satisfies FlowPreview;

/** Parity's acme/site Feature against the built-in flow. */
export const PARITY_COMPARE = [
  {
    "key": "feature.plan.model",
    "step": "plan",
    "from": null,
    "to": "c3/high"
  },
  {
    "key": "feature.implement.model",
    "step": "implement",
    "from": null,
    "to": "from the rating"
  },
  {
    "key": "feature.implement.instructions",
    "step": "implement",
    "from": null,
    "to": "Use the rules in docs/clean-code.md."
  },
  {
    "key": "feature.own",
    "step": "o1",
    "from": null,
    "to": "Command · pnpm audit --prod after Implement"
  },
  {
    "key": "feature.review.model",
    "step": "review",
    "from": null,
    "to": "c3/high"
  },
  {
    "key": "feature.review.instructions",
    "step": "review",
    "from": null,
    "to": "Use the rules in docs/clean-code.md."
  },
  {
    "key": "feature.review.prompt",
    "step": "review",
    "from": null,
    "to": "set"
  },
  {
    "key": "feature.review.options.focus",
    "step": "review",
    "from": null,
    "to": "Correctness, tests, and the plan's Done-when"
  },
  {
    "key": "feature.review.options.reviewers",
    "step": "review",
    "from": "claude",
    "to": "claude, command codex exec -s read-only --ephemeral --skip-git-repo-check - codex"
  },
  {
    "key": "feature.qa.ifFails",
    "step": "qa",
    "from": "stop",
    "to": "ask me"
  }
] satisfies FlowChange[];

/** Parity's acme/site History: its one saved version. */
export const PARITY_HISTORY_ONE = [
  {
    "doc": "1793352600000-flows-site",
    "at": "2026-10-30T09:30:00.000Z",
    "by": "desktop",
    "changes": [
      {
        "key": "feature.plan.model",
        "step": "plan",
        "from": null,
        "to": "c3/high"
      },
      {
        "key": "feature.implement.model",
        "step": "implement",
        "from": null,
        "to": "from the rating"
      },
      {
        "key": "feature.implement.instructions",
        "step": "implement",
        "from": null,
        "to": "Use the rules in docs/clean-code.md."
      },
      {
        "key": "feature.own",
        "step": "o1",
        "from": null,
        "to": "Command · pnpm audit --prod after Implement"
      },
      {
        "key": "feature.review.model",
        "step": "review",
        "from": null,
        "to": "c3/high"
      },
      {
        "key": "feature.review.instructions",
        "step": "review",
        "from": null,
        "to": "Use the rules in docs/clean-code.md."
      },
      {
        "key": "feature.review.prompt",
        "step": "review",
        "from": null,
        "to": "set"
      },
      {
        "key": "feature.review.options.focus",
        "step": "review",
        "from": null,
        "to": "Correctness, tests, and the plan's Done-when"
      },
      {
        "key": "feature.review.options.reviewers",
        "step": "review",
        "from": "claude",
        "to": "claude, command codex exec -s read-only --ephemeral --skip-git-repo-check - codex"
      },
      {
        "key": "feature.qa.ifFails",
        "step": "qa",
        "from": "stop",
        "to": "ask me"
      },
      {
        "key": "quick-fix.review.options.reviewers",
        "step": "review",
        "from": "claude",
        "to": "claude, command codex exec -s read-only --ephemeral --skip-git-repo-check - codex"
      },
      {
        "key": "quick-task.review.options.reviewers",
        "step": "review",
        "from": "claude",
        "to": "claude, command codex exec -s read-only --ephemeral --skip-git-repo-check - codex"
      },
      {
        "key": "f1",
        "step": null,
        "from": null,
        "to": "Docs only"
      },
      {
        "key": "labelRules.bug",
        "step": null,
        "from": null,
        "to": "quick-fix"
      },
      {
        "key": "labelRules.docs",
        "step": null,
        "from": null,
        "to": "f1"
      }
    ]
  }
] satisfies FlowVersion[];

/** Parity's acme/site History once an older version (Manual QA off) is taken. */
export const PARITY_HISTORY_TWO = [
  {
    "doc": "1793352600000-flows-site",
    "at": "2026-10-30T09:30:00.000Z",
    "by": "desktop",
    "changes": [
      {
        "key": "feature.plan.model",
        "step": "plan",
        "from": null,
        "to": "c3/high"
      },
      {
        "key": "feature.implement.model",
        "step": "implement",
        "from": null,
        "to": "from the rating"
      },
      {
        "key": "feature.implement.instructions",
        "step": "implement",
        "from": null,
        "to": "Use the rules in docs/clean-code.md."
      },
      {
        "key": "feature.own",
        "step": "o1",
        "from": null,
        "to": "Command · pnpm audit --prod after Implement"
      },
      {
        "key": "feature.review.model",
        "step": "review",
        "from": null,
        "to": "c3/high"
      },
      {
        "key": "feature.review.instructions",
        "step": "review",
        "from": null,
        "to": "Use the rules in docs/clean-code.md."
      },
      {
        "key": "feature.review.prompt",
        "step": "review",
        "from": null,
        "to": "set"
      },
      {
        "key": "feature.review.options.focus",
        "step": "review",
        "from": null,
        "to": "Correctness, tests, and the plan's Done-when"
      },
      {
        "key": "feature.review.options.reviewers",
        "step": "review",
        "from": "claude",
        "to": "claude, command codex exec -s read-only --ephemeral --skip-git-repo-check - codex"
      },
      {
        "key": "feature.qa.on",
        "step": "qa",
        "from": "off",
        "to": "on"
      },
      {
        "key": "feature.qa.ifFails",
        "step": "qa",
        "from": "stop",
        "to": "ask me"
      },
      {
        "key": "quick-fix.review.options.reviewers",
        "step": "review",
        "from": "claude",
        "to": "claude, command codex exec -s read-only --ephemeral --skip-git-repo-check - codex"
      },
      {
        "key": "quick-task.review.options.reviewers",
        "step": "review",
        "from": "claude",
        "to": "claude, command codex exec -s read-only --ephemeral --skip-git-repo-check - codex"
      },
      {
        "key": "f1",
        "step": null,
        "from": null,
        "to": "Docs only"
      },
      {
        "key": "labelRules.bug",
        "step": null,
        "from": null,
        "to": "quick-fix"
      },
      {
        "key": "labelRules.docs",
        "step": null,
        "from": null,
        "to": "f1"
      }
    ]
  },
  {
    "doc": "1793340000000-flows-site",
    "at": "2026-10-30T08:00:00.000Z",
    "by": "desktop",
    "changes": [
      {
        "key": "feature.qa.on",
        "step": "qa",
        "from": "on",
        "to": "off"
      }
    ]
  }
] satisfies FlowVersion[];

/** The change from now back to parity's older version. */
export const PARITY_RESTORE_OLDER = {
  "changes": [
    {
      "key": "feature.plan.model",
      "step": "plan",
      "from": "c3/high",
      "to": null
    },
    {
      "key": "feature.implement.model",
      "step": "implement",
      "from": "from the rating",
      "to": null
    },
    {
      "key": "feature.implement.instructions",
      "step": "implement",
      "from": "Use the rules in docs/clean-code.md.",
      "to": null
    },
    {
      "key": "feature.own",
      "step": "o1",
      "from": "Command · pnpm audit --prod after Implement",
      "to": null
    },
    {
      "key": "feature.review.model",
      "step": "review",
      "from": "c3/high",
      "to": null
    },
    {
      "key": "feature.review.instructions",
      "step": "review",
      "from": "Use the rules in docs/clean-code.md.",
      "to": null
    },
    {
      "key": "feature.review.prompt",
      "step": "review",
      "from": "set",
      "to": null
    },
    {
      "key": "feature.review.options.focus",
      "step": "review",
      "from": "Correctness, tests, and the plan's Done-when",
      "to": null
    },
    {
      "key": "feature.review.options.reviewers",
      "step": "review",
      "from": "claude, command codex exec -s read-only --ephemeral --skip-git-repo-check - codex",
      "to": "claude"
    },
    {
      "key": "feature.qa.on",
      "step": "qa",
      "from": "on",
      "to": "off"
    },
    {
      "key": "feature.qa.ifFails",
      "step": "qa",
      "from": "ask me",
      "to": "stop"
    },
    {
      "key": "quick-fix.review.options.reviewers",
      "step": "review",
      "from": "claude, command codex exec -s read-only --ephemeral --skip-git-repo-check - codex",
      "to": "claude"
    },
    {
      "key": "quick-task.review.options.reviewers",
      "step": "review",
      "from": "claude, command codex exec -s read-only --ephemeral --skip-git-repo-check - codex",
      "to": "claude"
    },
    {
      "key": "f1",
      "step": null,
      "from": "Docs only",
      "to": null
    },
    {
      "key": "labelRules.bug",
      "step": null,
      "from": "quick-fix",
      "to": null
    },
    {
      "key": "labelRules.docs",
      "step": null,
      "from": "f1",
      "to": null
    }
  ],
  "newCommands": [
    "Implement, tests first: instructions",
    "prompt of Review",
    "Review: instructions",
    "Review: focus"
  ],
  "leftOut": []
} satisfies FlowsChange;

/** Parity's acme/site own layer as a flow file. */
export const PARITY_EXPORT = {
  "text": "{\n  \"jarvis\": 1,\n  \"flows\": {\n    \"f1\": {\n      \"kind\": \"code\",\n      \"name\": \"Docs only\"\n    },\n    \"feature\": {\n      \"own\": [\n        {\n          \"id\": \"o1\",\n          \"kind\": {\n            \"command\": \"pnpm audit --prod\",\n            \"kind\": \"command\"\n          },\n          \"name\": \"Audit\",\n          \"point\": \"afterImplement\",\n          \"settings\": {\n            \"decides\": \"automatic\",\n            \"ifFails\": \"stop\",\n            \"instructions\": null,\n            \"model\": null,\n            \"on\": true,\n            \"options\": {\n              \"fixRounds\": 3,\n              \"kind\": \"checks\"\n            },\n            \"prompt\": null,\n            \"runWhen\": {\n              \"kind\": \"always\"\n            }\n          }\n        }\n      ],\n      \"steps\": {\n        \"implement\": {\n          \"instructions\": \"Use the rules in docs/clean-code.md.\",\n          \"model\": {\n            \"kind\": \"fromRating\"\n          }\n        },\n        \"plan\": {\n          \"model\": {\n            \"kind\": \"cell\",\n            \"step\": \"c3/high\"\n          }\n        },\n        \"qa\": {\n          \"ifFails\": \"askMe\"\n        },\n        \"review\": {\n          \"instructions\": \"Use the rules in docs/clean-code.md.\",\n          \"model\": {\n            \"kind\": \"cell\",\n            \"step\": \"c3/high\"\n          },\n          \"options\": {\n            \"blocksOn\": [\n              \"critical\",\n              \"important\"\n            ],\n            \"fixRounds\": 2,\n            \"focus\": \"Correctness, tests, and the plan's Done-when\",\n            \"kind\": \"review\",\n            \"reviewers\": [\n              {\n                \"class\": null,\n                \"effort\": null,\n                \"kind\": \"claude\"\n              },\n              {\n                \"argv\": [\n                  \"codex\",\n                  \"exec\",\n                  \"-s\",\n                  \"read-only\",\n                  \"--ephemeral\",\n                  \"--skip-git-repo-check\",\n                  \"-\"\n                ],\n                \"kind\": \"command\",\n                \"preset\": \"codex\"\n              }\n            ]\n          },\n          \"prompt\": \"Look for bugs, security holes, data loss, missing or wrong tests,\\nand code that does not do what the issue asks. Give each finding one\\nseverity: Critical, Important or Minor. Name the file and the line in\\nthe new code. Do not report a point that a formatter or a linter fixes.\\n\\nIn acme/site, every new route under src/api/ needs a test in tests/api/.\"\n        }\n      }\n    },\n    \"quick-fix\": {\n      \"steps\": {\n        \"review\": {\n          \"options\": {\n            \"blocksOn\": [\n              \"critical\",\n              \"important\"\n            ],\n            \"fixRounds\": 2,\n            \"focus\": null,\n            \"kind\": \"review\",\n            \"reviewers\": [\n              {\n                \"class\": null,\n                \"effort\": null,\n                \"kind\": \"claude\"\n              },\n              {\n                \"argv\": [\n                  \"codex\",\n                  \"exec\",\n                  \"-s\",\n                  \"read-only\",\n                  \"--ephemeral\",\n                  \"--skip-git-repo-check\",\n                  \"-\"\n                ],\n                \"kind\": \"command\",\n                \"preset\": \"codex\"\n              }\n            ]\n          }\n        }\n      }\n    },\n    \"quick-task\": {\n      \"steps\": {\n        \"review\": {\n          \"options\": {\n            \"blocksOn\": [\n              \"critical\",\n              \"important\"\n            ],\n            \"fixRounds\": 2,\n            \"focus\": null,\n            \"kind\": \"review\",\n            \"reviewers\": [\n              {\n                \"class\": null,\n                \"effort\": null,\n                \"kind\": \"claude\"\n              },\n              {\n                \"argv\": [\n                  \"codex\",\n                  \"exec\",\n                  \"-s\",\n                  \"read-only\",\n                  \"--ephemeral\",\n                  \"--skip-git-repo-check\",\n                  \"-\"\n                ],\n                \"kind\": \"command\",\n                \"preset\": \"codex\"\n              }\n            ]\n          }\n        }\n      }\n    }\n  },\n  \"labelRules\": [\n    {\n      \"label\": \"bug\",\n      \"flow\": \"quick-fix\"\n    },\n    {\n      \"label\": \"docs\",\n      \"flow\": \"f1\"\n    }\n  ]\n}\n"
} satisfies FlowsExport;

/** Parity's pasted file (the spec's IMPORTED) compared over every layer. */
export const PARITY_IMPORT = {
  "changes": [
    {
      "key": "feature.plan.model",
      "step": "plan",
      "from": "c3/high",
      "to": null
    },
    {
      "key": "feature.implement.model",
      "step": "implement",
      "from": "from the rating",
      "to": null
    },
    {
      "key": "feature.implement.instructions",
      "step": "implement",
      "from": "Use the rules in docs/clean-code.md.",
      "to": null
    },
    {
      "key": "feature.own",
      "step": "o1",
      "from": "Command · pnpm audit --prod after Implement",
      "to": null
    },
    {
      "key": "feature.review.model",
      "step": "review",
      "from": "c3/high",
      "to": null
    },
    {
      "key": "feature.review.instructions",
      "step": "review",
      "from": "Use the rules in docs/clean-code.md.",
      "to": null
    },
    {
      "key": "feature.review.prompt",
      "step": "review",
      "from": "set",
      "to": null
    },
    {
      "key": "feature.review.options.fixRounds",
      "step": "review",
      "from": "2",
      "to": "3"
    },
    {
      "key": "feature.review.options.focus",
      "step": "review",
      "from": "Correctness, tests, and the plan's Done-when",
      "to": null
    },
    {
      "key": "feature.review.options.reviewers",
      "step": "review",
      "from": "claude, command codex exec -s read-only --ephemeral --skip-git-repo-check - codex",
      "to": "claude"
    },
    {
      "key": "feature.qa.ifFails",
      "step": "qa",
      "from": "ask me",
      "to": "stop"
    },
    {
      "key": "feature.own",
      "step": "o9",
      "from": null,
      "to": "Command · pnpm db:check before the PR"
    },
    {
      "key": "quick-fix.review.options.reviewers",
      "step": "review",
      "from": "claude, command codex exec -s read-only --ephemeral --skip-git-repo-check - codex",
      "to": "claude"
    }
  ],
  "newCommands": [
    "Implement, tests first: instructions",
    "prompt of Review",
    "Review: instructions",
    "Review: focus",
    "pnpm db:check"
  ],
  "leftOut": [
    "Spikes in the file has the id of your flow Docs only, with another kind"
  ],
  "layer": {
    "shared": null,
    "flows": {
      "feature": {
        "name": null,
        "kind": null,
        "steps": {
          "review": {
            "on": null,
            "decides": null,
            "model": null,
            "instructions": null,
            "prompt": null,
            "runWhen": null,
            "ifFails": null,
            "options": {
              "kind": "review",
              "reviewers": [
                {
                  "kind": "claude",
                  "class": null,
                  "effort": null
                }
              ],
              "blocksOn": [
                "critical",
                "important"
              ],
              "fixRounds": 3,
              "focus": null
            }
          }
        },
        "own": [
          {
            "id": "o9",
            "point": "beforePr",
            "kind": {
              "kind": "command",
              "command": "pnpm db:check"
            },
            "name": "Check the schema",
            "settings": {
              "model": null,
              "instructions": null,
              "prompt": null,
              "on": true,
              "decides": "automatic",
              "runWhen": {
                "kind": "always"
              },
              "ifFails": "stop",
              "options": {
                "kind": "none"
              }
            }
          }
        ]
      },
      "quick-fix": {
        "name": null,
        "kind": null,
        "steps": {
          "qa": {
            "on": false,
            "decides": null,
            "model": null,
            "instructions": null,
            "prompt": null,
            "runWhen": null,
            "ifFails": null,
            "options": null
          }
        },
        "own": null
      },
      "quick-task": {
        "name": null,
        "kind": null,
        "steps": {
          "review": {
            "on": null,
            "decides": null,
            "model": null,
            "instructions": null,
            "prompt": null,
            "runWhen": null,
            "ifFails": null,
            "options": {
              "kind": "review",
              "reviewers": [
                {
                  "kind": "claude",
                  "class": null,
                  "effort": null
                },
                {
                  "kind": "command",
                  "preset": "codex",
                  "argv": [
                    "codex",
                    "exec",
                    "-s",
                    "read-only",
                    "--ephemeral",
                    "--skip-git-repo-check",
                    "-"
                  ]
                }
              ],
              "blocksOn": [
                "critical",
                "important"
              ],
              "fixRounds": 2,
              "focus": null
            }
          }
        },
        "own": null
      },
      "f1": {
        "name": "Docs only",
        "kind": "code",
        "steps": {},
        "own": null
      }
    },
    "labelRules": [
      {
        "label": "bug",
        "flow": "quick-fix"
      },
      {
        "label": "docs",
        "flow": "f1"
      }
    ],
    "deleted": []
  }
} satisfies FlowsImport;

/** Parity's Save to the repository: PR #57. */
export const PARITY_SAVED = {
  "branch": "jarvis/flows-0c52da2c9e01",
  "number": 57,
  "url": "https://github.com/acme/site/pull/57",
  "held": []
} satisfies FlowsSaved;

/** Parity's full prompt of Feature step 9, set here (its frame is `engine/prompts/review.frame.md`). */
export const PARITY_REVIEW_PROMPT = "Look for bugs, security holes, data loss, missing or wrong tests,\nand code that does not do what the issue asks. Give each finding one\nseverity: Critical, Important or Minor. Name the file and the line in\nthe new code. Do not report a point that a formatter or a linter fixes.\n\nIn acme/site, every new route under src/api/ needs a test in tests/api/.";
