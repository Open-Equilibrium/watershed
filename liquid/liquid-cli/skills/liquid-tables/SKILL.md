---
name: liquid-tables
description: For Liquid Tables: fields, formulas, Views, rows.
---

# Liquid Tables

Use `"{{LIQ}}"` (quote the path: it contains spaces) for Tables. Run `"{{LIQ}}" help tables` before you write rows.

- Change rows with `"{{LIQ}}" row add|set|rm`; read them with `"{{LIQ}}" table rows`, following its cursor; `"{{LIQ}}" view rows` reads a View, also one over several Tables.
- A row with a `page` has a Page of its own: read its fields and text with `"{{LIQ}}" page read <page>`.
- In a Table with an ID field, `APP-142` names its row wherever a row or its Page is asked for, and `--where ID=APP-142` finds it. New rows get their number by themselves; nobody writes it.
- Build with general parts: `"{{LIQ}}" table new` (fields as JSON on stdin), `field add|set|rm`, `option add|set|rm` and `view new|tab|set` for boards, calendars, filters and sorts. Make an App only when a View cannot show it. Rollups, totals, buttons and Automations are made in Liquid: ask the person.
