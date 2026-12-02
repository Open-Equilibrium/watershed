---
name: liquid-tables
description: For Liquid Tables: fields, formulas, Views, rows.
---

# Liquid Tables

Use `"{{LIQ}}"` (quote the path: it contains spaces) for Tables.

- `tables` lists the Tables you may read, by id, name and Area. `table rows <table>` reads rows with `--where field=value`, `--sort field[:desc]`, `--limit` and `--cursor`.
- Change rows with `row add <table> --set field=value`, `row set <table> <row> --set field=value` and `row rm <table> <row>`. Fields are named by name or id.
- Fields, formulas and Views have no commands yet. Ask the person to change them in Liquid.
- `help tables` prints the full list of these commands.
- A row that a Role may not change is refused with `denied`. Report it; do not retry.
