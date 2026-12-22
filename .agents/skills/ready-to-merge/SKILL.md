---
name: ready-to-merge
description: open PR, create PR, push, ready to merge, merge when ready, you can merge, review and fix, ship it.
---

# Ready to merge

Run this once the work is done, before you open the PR.

## 1. Commit

Commit the work, bring the branch up to date with its base (`origin/dev`, or `origin/main` for a hotfix), and run `pnpm verify`.

## 2. Two rounds of review and fix

Do exactly two rounds. In each one:

1. Pick the reviewer that fits the change from the table below, and start it with `delegate_task`. Call `orchestrator_capabilities` first if you have not yet in this thread.
   - `role: "review"`
   - `target`: the one in the reviewer's row
   - A `task` that stands on its own: the branch, its base, what the change is for, and to read `AGENTS.md` and review `git diff <base>...HEAD` for bugs and broken rules. It reports findings, most severe first, and changes no files.
2. End your turn. The reviewer's result wakes you.
3. Fix each real finding and commit. If a finding is wrong, skip it and note why.

The second round is a new `delegate_task`, never a message to the first reviewer. Pick its reviewer again; it can be the same model or another one.

| Reviewer | Pick it for | `target` |
| --- | --- | --- |
| Gemini Neon | Performance work, and simple, low-risk changes. It is the cheaper choice. | `{ providerInstanceId: "antigravity", model: "gemini-4-neon", options: { thought_level: "high" } }` |
| Claude Opus 5.6 | Any kind of change. It is the best of the three in every domain, and usually the model that did the work. | `{ providerInstanceId: "claudeAgent", model: "claude-opus-5-6", options: { effort: "high" } }` |
| GPT-6.3 Astra | Difficult, dangerous, or finicky work. It is extremely thorough. | `{ providerInstanceId: "codex", model: "gpt-6.3-astra", options: { reasoningEffort: "high" } }` |

## 3. Open the PR

Run `pnpm verify` again, push, and open the PR as `AGENTS.md` describes. Link it to the thread with `link_pull_request`.

## 4. Merge or wait

Merge only if the user said so in this thread, such as "merge when ready" or "you can merge it". Anything less is not permission.

- **Permission given**: call `watch_pull_request` and end your turn. Once the checks pass and nothing conflicts, merge with `gh pr merge <number> --merge`.
- **No permission**: call `watch_pull_request` and end your turn. Never merge.

Either way, when a check fails, fix it and push.
