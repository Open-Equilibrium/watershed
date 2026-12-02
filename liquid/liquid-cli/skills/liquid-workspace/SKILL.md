---
name: liquid-workspace
description: For any work in the person's Liquid Workspace (Pages, text, access, grants).
---

# Liquid Workspace

Work in the Workspace with Liquid's command line, `liq`. Run each command as `"{{LIQ}}" <command>` with the path written out in full (it contains spaces, so keep the quotes): do not store it in a variable, and do not pipe or chain commands.

- Start with `"{{LIQ}}" status`. It names the Workspace, your Role and your Area; act only within them.
- Topics: `help workspace` (access, failures, Proposals), `help tables` (rows), `help apps` (Apps). Read a topic before a command you have not used. `help --agent` prints all of them.
- Access is per thread. The person must allow this thread in Liquid's Chat first. `no_grant` means that is still pending: say so and wait. `denied` means the person refused this thread or its Role does not allow the action: stop and say so.
- A change that waits for the person returns `{"proposal": id}`. Liquid shows it to the person, who allows or denies it. Tell them it waits; do not file it again.
- Pages and text are Markdown. `page read` returns a Page as Markdown; `page import` brings Markdown files or folders in.
- Every command prints one JSON line. On failure, report the `error` message as it is and do not guess ids.
