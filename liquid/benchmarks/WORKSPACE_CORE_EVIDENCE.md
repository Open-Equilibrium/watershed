# Liquid Workspace core evidence

Observational evidence for `liquid-core`'s mutation pipeline, `liquid-storage`'s local replica and typing in the macOS app, kept under the [evidence convention](../../PERFORMANCE.md#evidence-convention).

## Environment

- Apple M6, 24 GB, macOS 27.0 (26A428), internal SSD; Rust 1.99.0, release build; `automerge` 0.12.0, `rusqlite` 0.41.1 with SQLCipher 4.19.0, except where a row names another version.
- Three rounds per record; each row names its date and commit, and older records are in Git history. Rows taken in one session under load compare only within it: the `3d8ee53c` rows ran about 2.4 times slower than the `f5395bb4` rows on the same day, and the `f5395bb4` and Markdown rows under a load average of 5–8.

## Workloads

| Workload | Command | Input | Exclusions |
| --- | --- | --- | --- |
| Typing | `/usr/bin/time -l target/release/examples/pipeline_observe` after `cargo build --release -p liquid-core --example pipeline_observe` | 10,000 keystrokes appended to one Section, each its own request and Action, with the in-memory store | Durable commit, bridge and UI |
| Long Page | the same run | 1,000 Sections, each added after the last; then one read of all the Page's Views in order; then its first Section given a tile and 1,000 more Sections added | the same |
| Database | the same run | A Database Block of 5,000 rows with a text, number, date and checkbox field, each field and row added last (ADR-0247; at `6aa3f03` after the last one) and each cell set as its own request; then one window of 100 rows, filtered by the checkbox and sorted by the number, and a Board's read: the rows grouped by the checkbox, each group's first 50 sorted by the number | the same |
| Opening a Table | `/usr/bin/time -l target/release/examples/pipeline_observe --table` | A Table of 10,000 rows with a text and a select field, opened 21 times in a newly opened Workspace with the in-memory store: its first 100 rows, the same window again, then its Board; then the same with 1,000 rows that have a Page, checking that none of the shown rows' Pages is loaded (ADR-0376) | Reading the encrypted replica, bridge and UI |
| Labels | `/usr/bin/time -l target/release/examples/pipeline_observe --labels` | A Table of 10,000 rows whose select field holds several of its 12 options, one per row and then three: opened 21 times as above, then one label added and one removed in each of 100 rows, each as its own request with a read of the Board after it (ADR-0388) | the same |
| A View over several Tables | `target/release/examples/joined_observe` after `cargo build --release -p liquid-core --example joined_observe` | 50,000 rows shown three ways: as one Table, as ten Tables of 5,000 and as one large Table with nine of 100; 200 rounds each of a changed cell and the reads that follow it, and of scrolling, with the in-memory store; processor time (ADR-0382) | Loading, bridge and UI |
| A Chart over time | `target/release/examples/past_observe` after `cargo build --release -p liquid-core --features test-clock --example past_observe` | A Table of 50,000 rows and 200,000 changes over 380 days, charted as the sum of a number of all rows not yet done, one point per day, with the in-memory store: the first read, the size of its index, then 200 changed cells, each with the Chart drawn again, and the first tip of a day once the Workspace was opened anew; with `--versions` one cell set 10,000 times instead, read as written and once more after the Table was packed and opened again (ADR-0395) | Loading, bridge and UI |
| Changes of a version | `target/release/examples/version_observe` after `cargo build --release -p liquid-core --features test-clock --example version_observe` | A Page of 1,000 Sections of 1 and of 10 lines with a Table of 10,000 rows, changed 200 and 5,000 times over 40 versions, with the in-memory store: 40 versions opened, each with what changed in it; processor time (ADR-0415) | Loading, bridge and UI |
| Row IDs | `/usr/bin/time -l target/release/examples/pipeline_observe --ids` | A Table of 50,000 rows with the in-memory store: opened 21 times, 21 rows added, an ID field added, 21 more rows added, then opened 21 times again, each time with one row searched by its ID and filtered by it (ADR-0386) | Reading and writing the encrypted replica, bridge and UI |
| Large paste | `target/release/examples/paste_observe <rows>` after `cargo build --release -p liquid-core --example paste_observe` | Rows of 10 columns written into an empty Table as one Action, as a paste does, with the in-memory store, then written over with other values, undone twice and redone (ADR-0398) | Reading the clipboard, writing the encrypted replica, bridge and UI |
| .csv import | `target/release/examples/import_observe <rows>` after `cargo build --release -p liquid-core --example import_observe` | A file of 10 columns read, checked and imported as a new Table with the in-memory store; then a second file that changes 9 cells of every row, undone; the Table exported; then the first import undone | Reading the file from disk, writing the encrypted replica, bridge and UI |
| Markdown import | `/usr/bin/time -l target/release/examples/pipeline_observe --markdown` | 200 Markdown files of 527 KiB together, each with two headings, 40 to-dos with bold, italic and a link to the next file, a thematic break, a table and a code block, imported into one folder as one Action with the in-memory store; then the folder's Page exported again with its subpages | Reading files, attachments, bridge and UI |
| Durable typing | `/usr/bin/time -l target/release/examples/replica_observe` after `cargo build --release -p liquid-storage --example replica_observe` | 2,000 keystrokes appended to one Section in an encrypted replica, each its own Action and durable commit; then 1,000 Sections on that Page | Bridge and UI |
| Reopening a long Page | `/usr/bin/time -l target/release/examples/replica_observe <path>` with the path that run printed | A new process opens the replica, finds the Page through its area and reads all its 1,001 Views in order | the same |
| Attachment | `/usr/bin/time -l target/release/examples/replica_observe --attachment` | A 256 MiB file added to a new encrypted replica in 1 MiB parts, each its own durable commit, with its SHA-256; then read back part by part (ADR-0305) | Reading the file from disk, bridge and UI |
| Whiteboard | `/usr/bin/time -l target/release/examples/replica_observe --whiteboard` | 2,000 strokes of 150 points drawn on a Whiteboard in an encrypted replica, each its own edit and durable commit; the Page closed and the board read whole; then a second board filled to its cap of 1,000,000 points, 100 strokes of 10,000, and read whole (ADR-0306) | Outlining and drawing strokes, bridge and UI |
| Typing in the app | `flutter drive --driver=test_driver/integration_test.dart --target=integration_test/typing_latency_test.dart -d macos --profile` in `liquid/app` | A new encrypted replica, shown by the app, once with a Page of 1,000 Sections, once with one Section of 5 Paragraphs and once with one of 5,000; 300 characters typed into the middle Paragraph of the first Section, one every 30 ms, each delivered as the change the system's text input reports; per keystroke the time the edit takes and the time until its frame is built, how long each frame waited between its vsync and its build, its build and its raster time; the run holds off App Nap and fails when that wait exceeds 50 ms at p95 | The keyboard and the system's text input before the app gets the text, and compositing and presenting the frame |
| Typing in a file | `flutter drive --driver=test_driver/integration_test.dart --target=integration_test/file_typing_test.dart -d macos --profile` in `liquid/app` | The editor of the Files tab, 600 × 600 points, with a Dart file of 500, 5,000 and 50,000 lines, each with and without word wrap; 60 characters typed near its top, one every 30 ms after the frame before, 6 at 50,000 lines; per keystroke the time to take the text and the time to build its frame | The keyboard and the system's text input, Meta-Harness, saving, raster and presenting |

## Observations

Changes of a version on 2026-12-25 at load average 32 to 35, one run of 40 versions each, median and p95 in milliseconds of processor time. A Section nobody edited since is read from the present state, once for both versions.

| Lines per Section | Edits | Version | What changed in it | Both |
|---:|---:|---:|---:|---:|
| 1 | 200 | 108 / 127 | 170 / 193 | 279 / 307 |
| 1 | 5,000 | 199 / 227 | 328 / 367 | 524 / 583 |
| 10 | 200 | 118 / 139 | 290 / 318 | 411 / 449 |
| 10 | 5,000 | 356 / 386 | 638 / 670 | 999 / 1,045 |

Imports of .csv files on 2026-12-25 at `a73bb9814`, load average 13 to 26, two runs of 1,000 rows and three of the others, in seconds. An import and its undo hold the Workspace until they end. 20,000 rows are the most one import takes; it shows its progress and can be canceled.

| Rows of 10 columns | Check | Import | Check an update | Update | Undo the update | Export | Undo the import |
|---|---:|---:|---:|---:|---:|---:|---:|
| 1,000 | 0.01–0.02 | 0.2–0.3 | 0.01–0.02 | 0.2–0.3 | 0.6–0.8 | 0.01 | 0.1–0.2 |
| 5,000 | 0.07–0.10 | 1.2–3.5 | 0.1–0.3 | 1.3–4.6 | 3.2–7.5 | 0.01–0.02 | 0.5–0.6 |
| 20,000 | 0.3–0.4 | 5.3–6.6 | 0.4–1.0 | 7.0–12.3 | 16.5–26.3 | 0.1–0.2 | 4.0–4.9 |

Large pastes on 2026-12-24 at `1f4308c4d`, load average 27 to 30, four runs of 10,000 rows and three of 1,000, in seconds. An undo also counts the cells changed since; in ten alternating runs with 3,000 rows that took 15% longer than `e3f68275b`, which does not count them, and undoing added rows 1.7 s instead of 0.8 s.

| Rows of 10 columns | Add | Change | Undo the change | Undo adding | Redo adding |
|---|---:|---:|---:|---:|---:|
| 1,000 | 0.2–0.5 | 0.4–0.7 | 1.3–1.8 | 0.5–0.8 | 0.4–0.6 |
| 10,000 | 2.5–6.3 | 3.3–7.6 | 9.9–21.4 | 4.5–11.2 | 2.8–8.0 |

Typing in the app before and after a Section became one line field, on 2026-12-23, one run of 300 keystrokes each, after at `f931d1f77`, profile build, 60 Hz display, load average 14 to 21, in milliseconds. From key to built frame, most of which is the wait for the next vsync, p95 was at most 17.9 ms after.

| Page | Edit p50 / p95, before | after | Frame build p50 / p95, before | after |
|---|---:|---:|---:|---:|
| 1,000 Sections of one Paragraph | 0.12 / 0.15 | 0.12 / 0.17 | 0.09 / 0.47 | 0.09 / 0.55 |
| One Section of 5 Paragraphs | 0.13 / 0.17 | 0.12 / 0.18 | 0.09 / 0.55 | 0.08 / 0.56 |
| One Section of 5,000 Paragraphs | 0.12 / 0.19 | 0.31 / 0.41 | 0.10 / 1.86 | 0.09 / 0.95 |

Typing in a file, on 2026-12-22, one run each, profile build, load average 12 to 30; median and p95 to build a keystroke's frame, in ms, with one text field for the whole file (`21c151ca0`) and with the [line field](../../GLOSSARY.md#pages-and-navigation):

| Lines | Before, not wrapped | After, not wrapped | Before, wrapped | After, wrapped |
| --- | --- | --- | --- | --- |
| 500 | 22.3 / 30.7 | 1.2 / 1.3 | 14.8 / 17.5 | 1.2 / 1.3 |
| 5,000 | 462 / 564 | 1.3 / 1.6 | 285 / 297 | 1.2 / 1.3 |
| 50,000 | 63,187 / 65,202 | 1.7 / 1.8 | 30,033 / 30,873 | 1.2 / 1.2 |

Taking the text took a median 67.8 ms before and 1.5 ms after at 50,000 lines.

Typing in the app, on 2026-12-23, runs of 300 keystrokes in one session, profile build, load average 13 to 20, two at `4265f761b` alternating with two on `main` at `3626cb718`; key to built frame and raster, in ms:

| Commit | Median | p99 | Max | Raster median / p99 |
| --- | --- | --- | --- | --- |
| `4265f761b` | 16.8 / 16.8 | 17.7 / 18.3 | 18.1 / 19.4 | 0.32 / 0.51 and 0.35 / 0.64 |
| `3626cb718` | 16.9 / 16.8 | 17.6 / 17.7 | 17.7 / 18.1 | 0.27 / 0.46 and 0.30 / 0.67 |

After the merge of its base `0c744b659`, one run each that day, load average 8 to 10: median, p95 and max 16.8, 17.6 and 18.1 ms at `290379adc`; 16.9, 17.6 and 18.8 ms at `0c744b659`.

The median of 2.1 ms below was measured with the display off, so compare it with neither. That the display explains the difference is likely but not tested; p99 and maximum agree.

Typing in the app, on 2026-12-22 at `1f8b5f172`, **display off**, one run of 300 keystrokes, profile build, load average about 15: a keystroke's frame was built after a median 2.1 ms, p99 18.2 ms and max 19.6 ms; frames waited a median 0.21 ms after their vsync, p95 0.65 ms; rasterizing took a median 0.41 ms, p99 0.62 ms and max 1.3 ms over 849 frames.

Before the workload used Sections and held off App Nap, on 2026-11-23 at `0d373b92`, one run of 300 keystrokes, profile build (Flutter 3.47.9): a keystroke's frame was built after a median 17.1 ms, p99 33.5 ms and max 33.8 ms, which includes waiting for the next 60 Hz vsync, so the text showed in the next or the second frame; rasterizing a frame took a median 0.27 ms, p99 0.81 ms and max 4.6 ms over 1,076 frames.

| Workload | Round 1 | Round 2 | Round 3 |
| --- | --- | --- | --- |
| Typing, per keystroke, into a Text Block before the search index (2026-11-02, `e095071`) | median 11.2 µs, p99 18.6 µs, max 3.8 ms | median 11.0 µs, p99 13.0 µs, max 3.8 ms | median 11.1 µs, p99 13.2 µs, max 3.8 ms |
| … into one Section, with the chunked search index (2026-11-30, `3d8ee53c`) | median 147.3 µs, p99 275.8 µs, max 4.13 ms | median 144.2 µs, p99 264.3 µs, max 4.04 ms | median 146.3 µs, p99 268.1 µs, max 4.15 ms |
| Adding a Text Block at the end of the long Page, before Sections (2026-11-22, `9f2b3e01`) | median 140 µs, p99 172 µs | median 141 µs, p99 176 µs | median 139 µs, p99 174 µs |
| … once the Page is arranged, up to 2,000 Text Blocks | median 195 µs, p99 250 µs | median 195 µs, p99 251 µs | median 195 µs, p99 247 µs |
| … once the Page is arranged, up to 2,000 Sections (2026-11-30, `f5395bb4`) | median 206 µs, p99 761 µs | median 173 µs, p99 249 µs | median 208 µs, p99 354 µs |
| Page of 1,000 Sections, per Section added at the end, with the incremental Section values refresh (2026-12-01, `f9243840` plus this change) | median 165 µs, p99 203 µs, max 2.16 ms | median 165 µs, p99 212 µs, max 2.19 ms | median 166 µs, p99 204 µs, max 2.18 ms |
| Reading the long Page's 1,000 Views in order, with Sections (2026-11-30, `f5395bb4`) | 0.07 ms | 0.02 ms | 0.03 ms |
| Peak memory footprint of the pipeline process, before the Database (2026-11-02, `e095071`) | 19.4 MB | 17.8 MB | 17.8 MB |
| Adding a Database row at the end, before the workload change (2026-11-03, `6aa3f03`) | median 55.7 µs, p99 90.2 µs, max 13.0 ms | median 53.7 µs, p99 82.5 µs, max 12.7 ms | median 52.7 µs, p99 85.6 µs, max 12.6 ms |
| … added last (2026-11-22, `6de4f29d`) | median 51.3 µs, p99 64.4 µs, max 0.15 ms | median 49.7 µs, p99 59.0 µs, max 0.15 ms | median 50.0 µs, p99 61.3 µs, max 0.15 ms |
| Setting one cell in the 5,000-row Database, with the row position map (2026-12-03, `7327f424`) | median 88.6 µs, p99 168 µs | median 80.0 µs, p99 113 µs | median 116.7 µs, p99 333 µs |
| A filtered, sorted window of 100 of the 5,000 rows, with formula fields (2026-11-22, `f3e288d3`; `main` measured 1.27–1.70 ms in the same session, so compare only within it) | 1.91 ms | 1.01 ms | 2.03 ms |
| Both groups with their first 50 rows each, sorted (`f3e288d3`; `main` 2.39–5.38 ms in the same session) | 2.90 ms | 2.19 ms | 3.35 ms |
| Peak memory footprint of the pipeline process, with the Database and Sections (2026-11-30, `f5395bb4`) | 115.0 MB | 110.9 MB | 113.2 MB |
| Opening a Table of 10,000 rows, before row Pages (2026-12-22, `0928a8f01`; load average 28–37 for these six rows, so compare only within them) | median 538 ms, p99 886 ms | median 839 ms, p99 1,017 ms | median 592 ms, p99 947 ms |
| … with row Pages, none written (2026-12-22, `0530d01fa`) | median 749 ms, p99 1,176 ms | median 628 ms, p99 903 ms | median 657 ms, p99 971 ms |
| … 1,000 rows with a Page | median 701 ms, p99 1,139 ms | median 711 ms, p99 895 ms | median 503 ms, p99 847 ms |
| The same 100 rows again: before / none written / 1,000 written | median 99 / 104 / 110 µs | median 102 / 100 / 98 µs | median 103 / 103 / 115 µs |
| Its Board, first 100 of each group: before / none written / 1,000 written | median 1.27 / 1.06 / 1.01 ms | median 1.28 / 1.17 / 1.13 ms | median 2.01 / 1.00 / 1.11 ms |
| Peak memory footprint of that process: before / with the 1,000 Pages written in it | 151.5 / 190.3 MB | 171.5 / 192.3 MB | 169.1 / 190.2 MB |
| Opening a Table of 10,000 rows with one / three labels each (2026-12-23, `0b0170c8a`; load average 9–28 for these five rows) | median 118 / 153 ms, p99 131 / 208 ms | median 116 / 138 ms, p99 141 / 147 ms | median 108 / 155 ms, p99 111 / 202 ms |
| … the same 100 rows again | median 75 / 79 µs | median 66 / 78 µs | median 60 / 80 µs |
| … its Board, first 100 of each group | median 1.02 / 1.77 ms | median 1.16 / 1.51 ms | median 0.70 / 1.51 ms |
| … changing one label, and the Board after that | median 290 / 343 µs, 0.94 / 1.45 ms | median 250 / 304 µs, 0.71 / 1.21 ms | median 243 / 352 µs, 0.68 / 1.46 ms |
| … peak memory footprint of that process | 199.5 MB | 196.4 MB | 200.4 MB |
| … that Board after a changed label (2026-12-23, `9925d70c9`; load average 28–32 for these two rows, so compare only within them) | median 1.30 / 1.98 ms | median 1.27 / 1.95 ms | median 1.65 / 1.69 ms |
| … a Board of 4 stages split by the 12 labels, 10 cards per cell, after a changed label | median 1.72 / 1.92 ms | median 1.64 / 2.30 ms | median 1.71 / 2.00 ms |
| A filter by empty cells of a Select / Link field over 10,000 rows (2026-12-23, `122034ace`; load average 15–17) | median 294 / 304 µs | median 319 / 317 µs | median 249 / 297 µs |
| A View over several Tables, one run (2026-12-22, `aa697948c`), medians for one Table / ten equal / one large and nine small: a changed cell and the window of 100 | 1.57 / 0.84 / 0.74 ms | — | — |
| … and its Board | 8.6 / 1.5 / 0.9 ms | — | — |
| … and the window, sorted | 76 / 3.0 / 1.0 ms | — | — |
| … scrolling: unsorted / sorted / the Board | 0.12 / 53 / 7.1 ms for one Table, 0.16 / 0.4 / 0.24 ms for ten | — | — |
| … a window with a sum | 30 / 11.5 / 9.5 ms | — | — |
| A Chart over time, 50,000 rows and 200,000 changes (2026-12-23, `ec66b06c7`; load average 20–25 on 12 cores for these four rows): first read, Workspace held / on a worker | 8.9 / 1,019 ms | 10.4 / 1,805 ms | 10.9 / 1,233 ms |
| … after a changed cell, Workspace held | median 0.10 ms, p95 0.18 ms, max 14.8 ms | median 0.10 ms, p95 0.24 ms, max 7.7 ms | median 0.12 ms, p95 0.21 ms, max 0.4 ms |
| … after a changed cell, on a worker | median 41.1 ms, p95 47.5 ms, max 89.7 ms | median 46.5 ms, p95 103 ms, max 160 ms | median 40.2 ms, p95 48.3 ms, max 62.2 ms |
| … its index in memory | 62.2 MB | 62.2 MB | 62.2 MB |
| … one cell set 10,000 times, 381 points, on a worker, five runs each in turns at the same load (17–26): before / with predecessors found by binary search (`197deb9ab` / `cc983c7b7`) | median 113 / 29 ms, fastest 55 / 23 ms, slowest 346 / 87 ms | — | — |
| … the same cell with the replica's packs, five runs (2026-12-23, merge of `0c744b659`; load average 18): as written / packed and opened again | median 23 / 20 ms on a worker; Workspace held 0.24 / 13.2 ms, the second with opening the Table | — | — |
| … first tip after opening, Workspace held, in turns at the same load (15–23): with the index of the whole Table / reading the named rows only (`6bb998aef` / `cc983c7b7`) | 899 / 0.29 ms | 792 / 0.63 ms | 822 / 0.52 ms |
| Opening a Table of 50,000 rows, first 100: before / with its IDs (2026-12-23, `381b104a9`; load average 13–25 for these rows, so compare only within them) | median 1.18 / 1.41 s | median 1.22 / 1.53 s | median 1.96 / 1.72 s |
| Adding a row to it: before / with its number | median 665 / 445 µs | median 249 / 449 µs | median 344 / 394 µs |
| Numbering its 50,000 rows when the ID field is added | 2.58 s | 2.07 s | 3.22 s |
| Finding a row by its ID, anywhere in the Workspace | median 240 µs, p99 613 µs | median 263 µs, p99 1,451 µs | median 244 µs, p99 555 µs |
| The same as a filter in the Table | median 3.25 ms | median 2.63 ms | median 2.82 ms |
| Peak memory footprint of that process | 1.48 GB | 1.65 GB | 1.53 GB |
| Packing a Table of 100,000 rows after many edits (2026-12-24, a probe with an encrypted replica; load average 14–38): inside an edit, Workspace held (`0fd550436`) | 0.8–1.6 s in 20 packings | — | — |
| … beside the edits, Workspace held to copy it / to store it / the background thread's processor time (`perf/big-documents`) | 19 / 252 ms / 1.8 s | 14 / 136 ms / 1.7 s | 14 / 159 ms / 2.1 s |
| The estimate of its memory with 100,000 rows / with 10,000 rows and 200,000 edits, against what is allocated: before | 209 of 219 MB / 147 of 86 MB | — | — |
| … counted by the rows of the index | 196 of 219 MB / 82 of 86 MB | — | — |
| Command Center search over all kinds, processor time, median of 5 (2026-12-24, a probe with an encrypted replica; load average 23–28): 5,000 Pages and a Section of 1 MB, typed "s" / "safari" / "safari ticket", before (`0fd550436`) | 5,478 / 187 / 1,164 ms | — | — |
| … one query for all kinds, the excerpt cut from the hit alone (`perf/search-and-versions`) | 72 / 38 / 92 ms | — | — |
| … a Table of 100,000 rows, before | 885 / 398 / 526 ms | — | — |
| … after | 279 / 137 / 261 ms | — | — |
| All versions of a row's Page, processor time, two rows: 100,000 rows and 20,000 edits / 10,000 rows and 200,000 edits / 10,000 rows and 20,000 edits, before (`0fd550436`) | 76.5 / 1,059 / 24.8 s | 76.4 / 1,048 / 24.5 s | — |
| … the row asked for only while a version waits (`perf/search-and-versions`); the longest round, 0.5–6.1 s of wall time, is the one that loads the Table | 2.9 / 1.1 / 0.2 s | 2.8 / 1.0 / 0.2 s | — |
| Importing the 200 Markdown files as one Action (2026-11-30, `3d8ee53c`) | 1.56 s | 1.89 s | 1.75 s |
| Exporting them again as 201 files, at `3d8ee53c` | 117 ms | 129 ms | 124 ms |
| Peak memory footprint of the import process, at `3d8ee53c` | 146.3 MB | 146.3 MB | 147.0 MB |
| Durable typing, per keystroke, into a Text Block with the search index written in each commit (2026-11-22, `f3ecaad6`) | median 3.09 ms, p99 7.07 ms, max 12.0 ms | median 3.12 ms, p99 7.91 ms, max 17.3 ms | median 3.04 ms, p99 7.99 ms, max 12.0 ms |
| … into one Section (2026-11-30, `f5395bb4`) | median 3.03 ms, p99 8.92 ms, max 16.6 ms | median 3.98 ms, p99 15.9 ms, max 65.4 ms | median 3.94 ms, p99 26.0 ms, max 53.2 ms |
| Peak memory footprint of the writing process, with Sections (2026-11-30, `f5395bb4`) | 11.8 MB | 11.7 MB | 11.9 MB |
| Replica on disk with its write-ahead log, with Sections (2026-11-30, `f5395bb4`) | 3.4 MiB | 3.4 MiB | 3.4 MiB |
| A new process reopening the long Page and reading its Views, with Sections (2026-11-30, `f5395bb4`) | 50.0 ms | 45.1 ms | 48.8 ms |
| Peak memory footprint of the reopening process | 20.0 MB | 21.1 MB | 19.9 MB |
| Adding the 256 MiB file, per 1 MiB part (2026-11-17, `1557b2a3`, `rusqlite` 0.42.0) | median 11.0 ms, p99 70.1 ms, max 90.0 ms | median 11.3 ms, p99 61.2 ms, max 75.0 ms | median 11.8 ms, p99 69.0 ms, max 76.2 ms |
| Adding it whole | 4.47 s, 57 MiB/s | 4.53 s, 56 MiB/s | 4.77 s, 54 MiB/s |
| Reading it back part by part | 0.27 s, 942 MiB/s | 0.26 s, 971 MiB/s | 0.27 s, 945 MiB/s |
| Peak memory footprint of the attachment process | 9.7 MB | 9.7 MB | 11.8 MB |
| Drawing a stroke of 150 points (2026-11-17, `aa72dab6`) | median 6.14 ms, p99 10.0 ms, max 56.0 ms | median 6.09 ms, p99 9.72 ms, max 48.1 ms | median 6.94 ms, p99 10.1 ms, max 49.8 ms |
| Loading the Page and reading its 2,000 strokes | 22.3 ms | 22.3 ms | 22.2 ms |
| … a board at its point cap | 33.9 ms | 33.7 ms | 34.0 ms |
| Peak memory footprint of the Whiteboard process | 130.9 MB | 130.9 MB | 131.7 MB |

Each loaded Database Block keeps its rows with their cells as an index beside the Page's document, as the View order is kept, so adding a row does not read every row and a window is filtered and sorted from memory (client architecture rule 13). The maximum while adding rows is the snapshot written after every 1,000 chunks, which grows with the Database; in the app the background thread writes it earlier, beside the edits. With the Database, the pipeline process holds 25,000 more Actions with their changes in the in-memory store, which accounts for most of its larger footprint.

Opening a Table loads none of its rows' Pages: a row's entry only says whether its Page is written. The cold times before and after row Pages overlap; the load on the machine moves them more than any difference between the two. The larger footprint includes writing the 1,000 Pages.

The snapshot written after a change of 10,000 edits or more keeps the opening as fast after the numbering as before it; without it, the change was replayed at each opening, at a median 3.8 s instead of 1.1 s in one run.

Each loaded Page keeps its View order as an index, so adding a Section at the end reads no View's content, and readers take a window of the order rather than all of it. A Section also writes its first Paragraph's marker; with no tiles left to carry between Sections, an arranged Page adds about as fast as one that is not.

A keystroke through the pipeline with the in-memory store costs about 14 µs: a probe at `f5395bb4` that left out the search entry measured 13.8 µs. The search entry is kept in chunks of about 1,000 characters: a commit reads the Section's stored chunks, compares them with its text and writes only the chunks that changed, so a keystroke at the end of a 10,000-character Section rewrites one chunk. Refreshing Section values only for what a mutation touched (`f9243840`) brought a Section added to a Page of 1,000 back to about 165 µs. The maximum is the snapshot the pipeline writes after every 1,000 chunks of a document. The pipeline checks a text position against the elements beside it rather than reading the whole text.

Each durable commit also rewrites the edited Section's search entry, which leaves the median as it was and lengthens the tail. A durable commit is almost entirely the flush to the storage medium: F_FULLFSYNC, which macOS needs for a commit to survive a power loss (ADR-0237). Typing is designed not to wait for a commit (client architecture rule 7), and the app joins keys typed in a row into one Action with a draft per key (rule 9). On 2026-12-23 (release build, load average 10 to 14, five rounds of 2,000 keys, old and new in turn) 40 joined keys at a time gave 50 Actions instead of 2,000, grew the file by 76 KiB instead of 2.0 MiB and wrote 5.6 KB per key to the log instead of 64 KB. A key took a median 3.0 to 4.0 ms instead of 4.0 to 5.2 ms, and 8.0 ms in one round under more load; p99 was 7 to 24 ms instead of 8 to 16 ms, 7 and 8 ms in the calmest rounds. The key that ends a stretch writes the Action and its own draft in one transaction and took a median 4.1 ms in the calm rounds, as long as any other.

Adding an attachment costs about 11 ms per 1 MiB part; memory stays flat, as each part is written and dropped. Bridge calls take the Workspace's lock for one part at a time, so other writes wait at most one part's commit.

A stroke's edit is a durable commit of its points, about 1.8 KB here, and of a dozen values; it also counts the board's live elements and points against their caps, which a probe at `aa72dab6` saw add about 1 µs per element: about 6 ms per stroke for the first 200 strokes and 8 ms for the last 200. The maxima are the snapshots after every 1,000 chunks. The process's footprint is mostly the second board's 12 MB of points, held by the document and its recorded Actions; reading a board at its cap, the most one ever crosses to Dart, takes about 34 ms.

An import writes each Section's text before its marks; unmarking every appended run instead took about three minutes for the same files. Most of the import's time and memory is Automerge's rich text: the 200 Pages hold 8,400 Paragraphs with their marks. The Action records the files' names, not their text.

Reopening is mostly Automerge loading the Page's snapshot; with Sections each of the 1,001 Blocks also holds a Paragraph marker, and the replica grew from 2.4 to 3.4 MiB.

Each of the 1,000 Sections is placed after the previous one and before the typing Block's View, so fractional indexing lengthens their sort keys by about one character per five placements: the longest has 204 characters, and all keys together take 104 KB.

### Raw output

Pipeline at `6aa3f03`, the Database part, per round:

```text
Database of 5000 rows, per row added at the end: median 55.7 µs, p99 90.2 µs, max 12991.1 µs
the same, per cell set: median 36.9 µs, p99 60.5 µs, max 319.7 µs
a window of 100 of its 1667 paid rows, sorted by amount: 0.81 ms
           100991624  peak memory footprint

Database of 5000 rows, per row added at the end: median 53.7 µs, p99 82.5 µs, max 12705.5 µs
the same, per cell set: median 34.8 µs, p99 50.5 µs, max 188.9 µs
a window of 100 of its 1667 paid rows, sorted by amount: 0.82 ms
           101204592  peak memory footprint

Database of 5000 rows, per row added at the end: median 52.7 µs, p99 85.6 µs, max 12604.3 µs
the same, per cell set: median 34.7 µs, p99 52.7 µs, max 185.5 µs
a window of 100 of its 1667 paid rows, sorted by amount: 0.88 ms
           100532848  peak memory footprint
```

Pipeline at `f5395bb4`, reading the long Page and the arranged Sections, per round:

```text
reading that Page's 1000 Views in order: 0.07 ms
the same Page arranged, per Block added at the end up to 2000: median 205.6 µs, p99 761.1 µs, max 14523.2 µs
           115016328  peak memory footprint

reading that Page's 1000 Views in order: 0.02 ms
the same Page arranged, per Block added at the end up to 2000: median 172.8 µs, p99 248.8 µs, max 4409.8 µs
           110854792  peak memory footprint

reading that Page's 1000 Views in order: 0.03 ms
the same Page arranged, per Block added at the end up to 2000: median 207.8 µs, p99 354.3 µs, max 6728.8 µs
           113197704  peak memory footprint
```

Replica at `f5395bb4`, writing, per round (reopening: 50.0, 45.1 and 48.8 ms; 20.0, 21.1 and 19.9 MB):

```text
typing, 2000 keystrokes, one durable commit each, per keystroke: median 3033.5 µs, p99 8915.1 µs, max 16640.9 µs
database with its log after both: 3.4 MiB
            11780624  peak memory footprint

typing, 2000 keystrokes, one durable commit each, per keystroke: median 3978.0 µs, p99 15948.0 µs, max 65376.6 µs
database with its log after both: 3.4 MiB
            11682296  peak memory footprint

typing, 2000 keystrokes, one durable commit each, per keystroke: median 3944.9 µs, p99 25984.0 µs, max 53192.3 µs
database with its log after both: 3.4 MiB
            11878904  peak memory footprint
```

Replica at `aa72dab6`, the Whiteboard workload, per round:

```text
drawing 2000 strokes of 150 points, per stroke: median 6139.1 µs, p99 10034.9 µs, max 55972.6 µs
loading the Page and reading its 2000 strokes: 22.3 ms
loading the Page and reading a board at its cap, 100 strokes of 10000 points: 33.9 ms
           130908712  peak memory footprint

drawing 2000 strokes of 150 points, per stroke: median 6093.6 µs, p99 9719.0 µs, max 48088.3 µs
loading the Page and reading its 2000 strokes: 22.3 ms
loading the Page and reading a board at its cap, 100 strokes of 10000 points: 33.7 ms
           130859560  peak memory footprint

drawing 2000 strokes of 150 points, per stroke: median 6944.9 µs, p99 10063.8 µs, max 49816.1 µs
loading the Page and reading its 2000 strokes: 22.2 ms
loading the Page and reading a board at its cap, 100 strokes of 10000 points: 34.0 ms
           131662376  peak memory footprint
```

Pipeline at `3d8ee53c`, Typing and Markdown import, per round:

```text
typing, 10000 keystrokes into one Section, per keystroke: median 147.3 µs, p99 275.8 µs, max 4131.8 µs
importing 200 Markdown files (527 KiB) as one Action: 1560.3 ms
exporting them again as 201 files: 116.7 ms
           146326104  peak memory footprint

typing, 10000 keystrokes into one Section, per keystroke: median 144.2 µs, p99 264.3 µs, max 4041.0 µs
importing 200 Markdown files (527 KiB) as one Action: 1891.5 ms
exporting them again as 201 files: 128.6 ms
           146309720  peak memory footprint

typing, 10000 keystrokes into one Section, per keystroke: median 146.3 µs, p99 268.1 µs, max 4149.5 µs
importing 200 Markdown files (527 KiB) as one Action: 1746.6 ms
exporting them again as 201 files: 124.4 ms
           147030616  peak memory footprint
```
