---
name: liquid-apps
description: For building or changing Liquid Apps.
---

# Liquid Apps

Arrange a fixed selection in Arrange mode. For a Gallery or Timeline that follows a Table, build an App.
Link a row’s Page with `` <a href={`row:projects/${row.id}`}>Open</a> `` using the connection alias and the row’s id.
If `growth` names a limit, page the query and draw only the visible page, then check again. A skipped size gives no assurance. The check repeats your rows, so an error about single rows can come from the repetition.

Run `"{{LIQ}}" help apps` and follow its workflow: it has the commands, the authoring guide, the App SDK and the limits. Quote the path: it contains spaces.

1. Make the App: `"{{LIQ}}" app new <page> <name>`.
2. Write each file with `"{{LIQ}}" app draft write <app> <path> --file <file>` and bind each connection with `"{{LIQ}}" app draft connect <app> <alias> <table>`.
3. Check with `"{{LIQ}}" app check <app>`, fix what it reports, press with `"{{LIQ}}" app press <app> "#<id>"`, then `"{{LIQ}}" app check <app> --done`.
4. Render the draft with `"{{LIQ}}" app render <app> <file.png>`, also `--dark` and `--width 340`, and look at each picture.
5. Summarize with `"{{LIQ}}" app draft summary <app> "<line>"`; the person reviews and applies the draft in Liquid.
6. End your reply with `[<name>](<ref>)` on a line of its own, `ref` as `app new` or `app read` prints it: Liquid shows the App live there.
