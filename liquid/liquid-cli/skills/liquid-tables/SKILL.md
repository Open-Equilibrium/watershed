---
name: liquid-tables
description: For Liquid Tables: fields, formulas, Views, rows.
---

# Liquid Tables

Use `"{{LIQ}}"` (quote the path: it contains spaces) for Tables. Run `"{{LIQ}}" help tables` before you write rows.

- Change rows with `"{{LIQ}}" row add|set|rm`; read them with `"{{LIQ}}" table rows`, following its cursor. Name the fields you need with `--field`, and change many rows with one command.
- A row with a `page` has a Page of its own: read its fields and text with `"{{LIQ}}" page read <page>`.
- Fields, formulas and Views are changed in Liquid, not with liq. Ask the person to change them there.
