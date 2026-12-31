---
name: liquid-tables
description: For Liquid Tables: fields, formulas, Views, rows.
---

# Liquid Tables

Use `"{{LIQ}}"` (quote the path: it contains spaces) for Tables. Run `"{{LIQ}}" help tables` before you write rows.

- Change rows with `"{{LIQ}}" row add|set|rm`; read them with `"{{LIQ}}" table rows`, following its cursor; `"{{LIQ}}" view rows` reads a View, also one over several Tables. Name the fields you need with `--field`, and change many rows with one command.
- Let Liquid find and count: `--where Amount:above=5000`, `:below`, `:between` for two days and `:contains` for a part of a text, with `--total`, instead of reading every row to compare it yourself.
- Bring a .csv file in with `"{{LIQ}}" table import`, first with `--dry-run`. New Tables go under a Page with `--under` or into an area with `--area`; `"{{LIQ}}" areas` lists the areas.
- A row with a `page` has a Page of its own: read its fields and text with `"{{LIQ}}" page read <page>`.
- Read a Chart with `"{{LIQ}}" chart read <page> <chart>`, for example the work left per day; never work it out from the rows of today.
- In a Table with an ID field, `APP-142` names its row wherever a row or its Page is asked for, and `--where ID=APP-142` finds it. New rows get their number by themselves; nobody writes it.
- Take a row into another Table with `"{{LIQ}}" row move`, never by adding it there and removing it here: it keeps its ID, Page, comments and links. The person decides on it; `--dry-run` shows where each field goes.
- Two rows for the same thing become one with `"{{LIQ}}" row merge <keep> <other>`, never by copying values and removing a row: links to the other row follow. When it names fields that differ, choose with `--prefer` only if you know which value is right; otherwise ask the person.
- Build with general parts: `"{{LIQ}}" table new` (fields as JSON on stdin), `field add|set|rm`, `option add|set|rm` and `view new|tab|set` for boards, calendars, filters and sorts, and `automation list|set` for what shall happen by itself when a row is added, a field changes or a button is clicked. Make an App only when a View cannot show it. Rollups, totals and buttons are made in Liquid: ask the person.
