---
name: liquid-apps
description: For building or changing Liquid Apps.
---

# Liquid Apps

An App is built as a draft. Agents never apply a draft; the person reviews and applies it in Liquid.

1. Read `"{{LIQ}}" help apps`: the App SDK (`app`, `table`, `connection`, `query`, `action`), the limits and the commands.
   An existing Table is reached through a connection: declare `connections: { workouts: connection() }` and read it with `db.table("workouts")`. Do not declare a Table with the same name. A connection can be bound only once the App declares it, so the first check reports it as not bound: say so. After the person applies the draft, they bind the connection to the Table in the App's Connections dialog; then write a new draft and check again.
2. Write each file: `"{{LIQ}}" app draft write <app> <path> --file <file>`.
3. Run `"{{LIQ}}" app check <app>`. It builds the draft, runs it on test data in a copy and lists the UI with #ids.
4. Fix every error it reports. Press through the UI with `app press <app> #<id>`, and run actions with `app run <app> <action>`.
5. When a check runs clean, mark it with `app check <app> --done`.
6. Write a one-line summary: `"{{LIQ}}" app draft summary <app> "<line>"`.
7. Tell the person the draft is ready and ask them to review and apply it in Liquid.
