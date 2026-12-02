---
name: liquid-tables
description: For Liquid Tables: fields, formulas, Views, rows.
---

# Liquid Tables

Use `"{{LIQ}}"` (quote the path: it contains spaces) for Tables.

- `tables` lists the Tables you may read. `table read <table>` returns a Table's fields (name, kind, select options, formula text) and the Views that show it. Read it before you write rows.
- `table rows <table>` reads rows with `--where field=value`, `--sort field[:desc]`, `--limit` and `--cursor`.
- Change rows with `row add <table> --set field=value`, `row set <table> <row> --set field=value` and `row rm <table> <row>`. Fields are named by name or id.
- Fields, formulas and Views are changed in Liquid, not with liq. Ask the person to change them there.
- `help tables` prints the full list of these commands.
- A row that a Role may not change is refused with `denied`. Report it; do not retry.
