---
name: liquid-apps
description: For building or changing Liquid Apps.
---

# Liquid Apps

Run `"{{LIQ}}" help apps` and follow its workflow: it has the commands, the App SDK and the limits. Quote the path: it contains spaces.

1. Make the App: `"{{LIQ}}" app new <page> <name>`.
2. Write each file with `"{{LIQ}}" app draft write <app> <path> --file <file>` and bind each connection with `"{{LIQ}}" app draft connect <app> <alias> <table>`.
3. Check with `"{{LIQ}}" app check <app>`, fix what it reports, press with `"{{LIQ}}" app press <app> "#<id>"`, then `"{{LIQ}}" app check <app> --done`.
4. Summarize with `"{{LIQ}}" app draft summary <app> "<line>"`; the person reviews and applies the draft in Liquid.
5. End your reply with `[<name>](<ref>)` on a line of its own, `ref` as `app new` or `app read` prints it: Liquid shows the App live there.
