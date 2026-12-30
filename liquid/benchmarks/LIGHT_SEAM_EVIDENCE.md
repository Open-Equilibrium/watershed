# Liquid Light seam performance evidence

Observational evidence for scrolling past many [Light seams](../../docs/design/guidelines.md#light-seam), kept under the [evidence convention](../../PERFORMANCE.md#evidence-convention). No threshold applies.

## Environment

- Apple M6, macOS 27.0, 60 Hz display, Flutter 3.47.9 profile build.
- One run each on 2026-12-23 while other jobs ran on the same Mac: Light seams at `5ac45d958`, former marks (tint and underline) at `d5e82350b`.

## Workload

`flutter drive --driver=test_driver/integration_test.dart --target=integration_test/seam_scroll_test.dart -d macos --profile` in `liquid/app`: a Page of 500 text Blocks and a Page with one Table of 500 rows, each without marks and with every Block or every row's Name cell marked; 400 wheel events of 60 px, one every 16 ms after its frame, 200 down and 200 back. New seams run their light as they scroll into view. The Column holds 500 lines above 500 seams, 60 render objects under its scroller as a board's card is on a Page (50), and never scrolls to a seam: their lights have all run, or all wait to be seen. After frame is the work between painting and the end of the frame, where waiting places are checked; the build time ends before it. The Light seams ran on the Rust core, the former marks on a stand-in for it. Excludes sync.

## Observations

Milliseconds, p50 / p95 / max.

| Thing | Marks | Event to frame built | Build | Raster | After frame |
| --- | --- | --- | --- | --- | --- |
| Page | no marks | 14.90 / 16.47 / 31.34 | 0.50 / 0.69 / 3.05 | 0.56 / 0.74 / 1.16 | 0.05 / 0.09 / 0.49 |
| Page | 500 Light seams | 14.83 / 16.20 / 16.86 | 0.58 / 0.74 / 3.06 | 0.78 / 0.96 / 5.30 | 0.05 / 0.09 / 0.44 |
| Page | 500 former marks | 14.55 / 16.34 / 22.16 | 0.53 / 1.08 / 10.71 | 0.89 / 1.04 / 2.62 | – |
| Page | no marks, former build | 14.78 / 16.26 / 26.75 | 0.45 / 0.73 / 9.65 | 0.67 / 0.86 / 5.61 | – |
| Table | no marks | 14.98 / 16.74 / 17.36 | 0.12 / 0.66 / 1.81 | 0.65 / 0.84 / 1.97 | 0.04 / 0.05 / 0.09 |
| Table | 500 Light seams | 14.98 / 16.70 / 23.01 | 0.13 / 0.75 / 3.05 | 0.85 / 0.97 / 1.80 | 0.03 / 0.05 / 0.33 |
| Table | 500 former marks | 14.54 / 16.92 / 20.05 | 0.15 / 1.40 / 6.23 | 1.05 / 1.41 / 6.60 | – |
| Table | no marks, former build | 14.62 / 16.53 / 21.49 | 0.13 / 1.27 / 6.42 | 0.94 / 1.17 / 2.20 | – |
| Column | 500 seen seams below the view | 14.82 / 16.86 / 26.44 | 0.09 / 1.95 / 4.12 | 0.36 / 0.55 / 3.42 | 0.02 / 0.03 / 0.42 |
| Column | 500 waiting seams below the view | 14.88 / 17.24 / 24.99 | 0.10 / 1.65 / 4.05 | 0.38 / 0.56 / 1.77 | 0.39 / 0.61 / 1.46 |

Against the same Page or Table without marks, 500 seams change the raster time at p95 by +0.2 and +0.1 ms and event to frame by nothing measurable. The former marks measured no faster; that run was slower without marks too, so the two builds compare only roughly.

500 waiting places first walked all their ancestors in every frame, 1.24 / 3.59 / 23.99 ms after the frame; looking at each shared ancestor once per frame brought that to the last row. A board column starts with 50 cards, so fewer wait in the app.

Raw output: `git show 4493293e5:liquid/benchmarks/LIGHT_SEAM_EVIDENCE.md`.
