---
name: liquid-workspace
description: For any work in the person's Liquid Workspace (Pages, text, access, grants).
---

# Liquid Workspace

Work in the Workspace with Liquid's command line, `liq`. Run each command as `"{{LIQ}}" <command>` with the path written out in full (it contains spaces, so keep the quotes): do not store it in a variable, and do not pipe or chain commands.

- Start with `"{{LIQ}}" status`. It names the Workspace, your Role and your Area; act only within them.
- Read `"{{LIQ}}" help --agent` (or one topic: `workspace`, `tables`, `apps`) before a command you have not used.
- Report a failure's `error` message as it is and do not guess ids.
