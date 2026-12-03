# Liquid Workspace core evidence

Observational evidence for `liquid-core`'s mutation pipeline, `liquid-storage`'s local replica and typing in the macOS app, kept under the [evidence convention](../../PERFORMANCE.md#evidence-convention).

## Environment

- Apple M6, 24 GB, macOS 27.0 (26A428), internal SSD; Rust 1.99.0, release build; `automerge` 0.12.0, `rusqlite` 0.41.1 with SQLCipher 4.19.0.
- Observed on 2026-11-02 at commit `e095071`, three rounds; Durable typing again on 2026-11-22 at `f3ecaad6`, three rounds, once each commit also wrote the search index (ADR-0237), and its memory and replica size at `38936997`, where the index grew the replica from 2.1 to 2.4 MiB; a later rerun that day measured a per-keystroke median of 4.0 ms for `main` and the branch alike, so those rows compare only within one session; the Typing and Long Page workloads again on 2026-11-22 at `9f2b3e01`, three rounds, after the Long Page workload added an arranged Page (ADR-0312). The Database workload was observed on 2026-11-03 at `6aa3f03`, three rounds, after its workload change on 2026-11-06 at `e4193e5`, three rounds, with rows added last (ADR-0247), then on 2026-11-22 at `6de4f29d`, three rounds, with a Board's grouped read added (ADR-0311), and its window and grouped reads again on 2026-11-22 at `f3e288d3`, three rounds, once each read also computes formula fields and their dependencies (ADR-0315); `main` measured 1.27–1.70 ms and 2.39–5.38 ms in the same session, so those rows compare only within one session. The attachment workload was observed on 2026-11-17 at `1557b2a3`, three rounds, with `rusqlite` 0.42.0, and the Whiteboard workload on 2026-11-17 at `aa72dab6`, three rounds. The Typing, Long Page, Durable typing and Reopening workloads moved to Sections (ADR-0322) and were observed on 2026-11-30 at `f5395bb4`, three rounds, and Markdown import that day at `386343bf`, three rounds under a load average of about 5, while another session built on the same machine (load average 5–8), so those rows are noisier than the ones before them. The chunked search index was observed on 2026-11-30 at `3d8ee53c`, three rounds (Typing, Sections and Markdown import), beside the single-row index and a skipped Section value refresh, both measured in the same session without being committed. That machine was about 2.4 times slower than on 2026-11-30 at `f5395bb4` (the single-row Typing median was 140 µs, against 58 µs then), so these rows compare only with each other.

## Workloads

| Workload | Command | Input | Exclusions |
| --- | --- | --- | --- |
| Typing | `/usr/bin/time -l target/release/examples/pipeline_observe` after `cargo build --release -p liquid-core --example pipeline_observe` | 10,000 keystrokes appended to one Section, each its own request and Action, with the in-memory store | Durable commit, bridge and UI |
| Long Page | the same run | 1,000 Sections, each added after the last; then one read of all the Page's Views in order; then its first Section given a tile and 1,000 more Sections added | the same |
| Database | the same run | A Database Block of 5,000 rows with a text, number, date and checkbox field, each field and row added last (ADR-0247; at `6aa3f03` after the last one) and each cell set as its own request; then one window of 100 rows, filtered by the checkbox and sorted by the number, and a Board's read: the rows grouped by the checkbox, each group's first 50 sorted by the number | the same |
| Markdown import | `/usr/bin/time -l target/release/examples/pipeline_observe --markdown` | 200 Markdown files of 527 KiB together, each with two headings, 40 to-dos with bold, italic and a link to the next file, a thematic break, a table and a code block, imported into one folder as one Action with the in-memory store; then the folder's Page exported again with its subpages | Reading files, attachments, bridge and UI |
| Durable typing | `/usr/bin/time -l target/release/examples/replica_observe` after `cargo build --release -p liquid-storage --example replica_observe` | 2,000 keystrokes appended to one Section in an encrypted replica, each its own Action and durable commit; then 1,000 Sections on that Page | Bridge and UI |
| Reopening a long Page | `/usr/bin/time -l target/release/examples/replica_observe <path>` with the path that run printed | A new process opens the replica, finds the Page through its area and reads all its 1,001 Views in order | the same |
| Attachment | `/usr/bin/time -l target/release/examples/replica_observe --attachment` | A 256 MiB file added to a new encrypted replica in 1 MiB parts, each its own durable commit, with its SHA-256; then read back part by part (ADR-0305) | Reading the file from disk, bridge and UI |
| Whiteboard | `/usr/bin/time -l target/release/examples/replica_observe --whiteboard` | 2,000 strokes of 150 points drawn on a Whiteboard in an encrypted replica, each its own edit and durable commit; the Page closed and the board read whole; then a second board filled to its cap of 1,000,000 points, 100 strokes of 10,000, and read whole (ADR-0306) | Outlining and drawing strokes, bridge and UI |
| Typing in the app | `flutter drive --driver=test_driver/integration_test.dart --target=integration_test/typing_latency_test.dart -d macos --profile` in `liquid/app` | A new encrypted replica with a Page of 1,000 Text Blocks, shown by the app; 300 characters typed into its first Block, one every 30 ms, each delivered as the system's text input delivers it; per keystroke the time until its frame is built, and each frame's raster time | The keyboard and the system's text input before the app gets the text, and compositing and presenting the frame |

## Observations

Typing in the app, on 2026-11-23 at `0d373b92`, one run of 300 keystrokes, profile build (Flutter 3.47.9): a keystroke's frame was built after a median 17.1 ms, p99 33.5 ms and max 33.8 ms, which includes waiting for the next 60 Hz vsync, so the text showed in the next or the second frame (Text Blocks; not yet observed with Sections); rasterizing a frame took a median 0.27 ms, p99 0.81 ms and max 4.6 ms over 1,076 frames.

| Workload | Round 1 | Round 2 | Round 3 |
| --- | --- | --- | --- |
| Typing, per keystroke, into a Text Block before the search index (2026-11-02, `e095071`) | median 11.2 µs, p99 18.6 µs, max 3.8 ms | median 11.0 µs, p99 13.0 µs, max 3.8 ms | median 11.1 µs, p99 13.2 µs, max 3.8 ms |
| … into one Section, with the search index (2026-11-30, `f5395bb4`) | median 58.0 µs, p99 207 µs, max 8.6 ms | median 56.1 µs, p99 108 µs, max 4.7 ms | median 70.0 µs, p99 203 µs, max 5.8 ms |
| … into one Section, with the chunked search index (2026-11-30, `3d8ee53c`) | median 147.3 µs, p99 275.8 µs, max 4.13 ms | median 144.2 µs, p99 264.3 µs, max 4.04 ms | median 146.3 µs, p99 268.1 µs, max 4.15 ms |
| … into one Section, with one row for the Section, in the same session (not committed) | median 139.6 µs, p99 257.7 µs, max 4.12 ms | median 142.9 µs, p99 272.9 µs, max 4.40 ms | median 141.2 µs, p99 262.0 µs, max 4.11 ms |
| Adding a Text Block at the end of the long Page, before Sections (2026-11-22, `9f2b3e01`) | median 140 µs, p99 172 µs | median 141 µs, p99 176 µs | median 139 µs, p99 174 µs |
| … once the Page is arranged, up to 2,000 Text Blocks | median 195 µs, p99 250 µs | median 195 µs, p99 251 µs | median 195 µs, p99 247 µs |
| Adding a Section at the end of the long Page (2026-11-30, `f5395bb4`) | median 208 µs, p99 1.6 ms | median 163 µs, p99 216 µs | median 192 µs, p99 414 µs |
| … once the Page is arranged, up to 2,000 Sections | median 206 µs, p99 761 µs | median 173 µs, p99 249 µs | median 208 µs, p99 354 µs |
| Page of 1,000 Sections, per Section added at the end, with the chunked index (2026-11-30, `3d8ee53c`) | median 8.94 ms, p99 28.5 ms, max 47.0 ms | median 8.97 ms, p99 18.1 ms, max 20.3 ms | median 8.93 ms, p99 18.0 ms, max 21.5 ms |
| Page of 1,000 Sections, per Section added at the end, with the incremental Section values refresh (2026-12-01, `f9243840` plus this change) | median 165 µs, p99 203 µs, max 2.16 ms | median 165 µs, p99 212 µs, max 2.19 ms | median 166 µs, p99 204 µs, max 2.18 ms |
| Reading the long Page's 1,000 Views in order, with Sections (2026-11-30, `f5395bb4`) | 0.07 ms | 0.02 ms | 0.03 ms |
| Peak memory footprint of the pipeline process, before the Database (2026-11-02, `e095071`) | 19.4 MB | 17.8 MB | 17.8 MB |
| Adding a Database row at the end, before the workload change (2026-11-03, `6aa3f03`) | median 55.7 µs, p99 90.2 µs, max 13.0 ms | median 53.7 µs, p99 82.5 µs, max 12.7 ms | median 52.7 µs, p99 85.6 µs, max 12.6 ms |
| … added last (2026-11-22, `6de4f29d`) | median 51.3 µs, p99 64.4 µs, max 0.15 ms | median 49.7 µs, p99 59.0 µs, max 0.15 ms | median 50.0 µs, p99 61.3 µs, max 0.15 ms |
| Setting one cell in the 5,000-row Database, before the row position map (2026-12-03, `cb6f5356`, same session, load average 3–9) | median 90.0 µs, p99 121 µs | median 90.1 µs, p99 130 µs | median 124.7 µs, p99 603 µs |
| … with the row position map (2026-12-03, `7327f424`) | median 88.6 µs, p99 168 µs | median 80.0 µs, p99 113 µs | median 116.7 µs, p99 333 µs |
| A filtered, sorted window of 100 of the 5,000 rows | 1.91 ms | 1.01 ms | 2.03 ms |
| Both groups with their first 50 rows each, sorted | 2.90 ms | 2.19 ms | 3.35 ms |
| Peak memory footprint of the pipeline process, with the Database and Sections (2026-11-30, `f5395bb4`) | 115.0 MB | 110.9 MB | 113.2 MB |
| Importing the 200 Markdown files as one Action (2026-11-30, `386343bf`) | 0.92 s | 0.89 s | 0.89 s |
| Importing the 200 Markdown files as one Action (2026-11-30, `3d8ee53c`) | 1.56 s | 1.89 s | 1.75 s |
| Exporting them again as 201 files | 56.4 ms | 56.1 ms | 56.5 ms |
| Exporting them again as 201 files, at `3d8ee53c` | 117 ms | 129 ms | 124 ms |
| Peak memory footprint of the import process | 148.4 MB | 146.3 MB | 146.3 MB |
| Peak memory footprint of the import process, at `3d8ee53c` | 146.3 MB | 146.3 MB | 147.0 MB |
| Durable typing, per keystroke, into a Text Block with the search index written in each commit (2026-11-22, `f3ecaad6`) | median 3.09 ms, p99 7.07 ms, max 12.0 ms | median 3.12 ms, p99 7.91 ms, max 17.3 ms | median 3.04 ms, p99 7.99 ms, max 12.0 ms |
| … into one Section (2026-11-30, `f5395bb4`) | median 3.03 ms, p99 8.92 ms, max 16.6 ms | median 3.98 ms, p99 15.9 ms, max 65.4 ms | median 3.94 ms, p99 26.0 ms, max 53.2 ms |
| Peak memory footprint of the writing process, with Sections (2026-11-30, `f5395bb4`) | 11.8 MB | 11.7 MB | 11.9 MB |
| Replica on disk with its write-ahead log, with Sections (2026-11-30, `f5395bb4`) | 3.4 MiB | 3.4 MiB | 3.4 MiB |
| A new process reopening the long Page and reading its Views, with Sections (2026-11-30, `f5395bb4`) | 50.0 ms | 45.1 ms | 48.8 ms |
| Peak memory footprint of the reopening process | 20.0 MB | 21.1 MB | 19.9 MB |
| Adding the 256 MiB file, per 1 MiB part | median 11.0 ms, p99 70.1 ms, max 90.0 ms | median 11.3 ms, p99 61.2 ms, max 75.0 ms | median 11.8 ms, p99 69.0 ms, max 76.2 ms |
| Adding it whole | 4.47 s, 57 MiB/s | 4.53 s, 56 MiB/s | 4.77 s, 54 MiB/s |
| Reading it back part by part | 0.27 s, 942 MiB/s | 0.26 s, 971 MiB/s | 0.27 s, 945 MiB/s |
| Peak memory footprint of the attachment process | 9.7 MB | 9.7 MB | 11.8 MB |
| Drawing a stroke of 150 points | median 6.14 ms, p99 10.0 ms, max 56.0 ms | median 6.09 ms, p99 9.72 ms, max 48.1 ms | median 6.94 ms, p99 10.1 ms, max 49.8 ms |
| Loading the Page and reading its 2,000 strokes | 22.3 ms | 22.3 ms | 22.2 ms |
| … a board at its point cap | 33.9 ms | 33.7 ms | 34.0 ms |
| Peak memory footprint of the Whiteboard process | 130.9 MB | 130.9 MB | 131.7 MB |

Each loaded Database Block keeps its rows with their cells as an index beside the Page's document, as the View order is kept, so adding a row does not read every row and a window is filtered and sorted from memory (client architecture rule 13). The maximum while adding rows is the snapshot written after every 1,000 chunks, which grows with the Database. With the Database, the pipeline process holds 25,000 more Actions with their changes in the in-memory store, which accounts for most of its larger footprint.

Each loaded Page keeps its View order as an index, so adding a Section at the end reads no View's content, and readers take a window of the order rather than all of it. A Section also writes its first Paragraph's marker; with no tiles left to carry between Sections, an arranged Page adds about as fast as one that is not.

A keystroke through the pipeline with the in-memory store costs about 14 µs: a probe at `f5395bb4` that left out the search entry measured 13.8 µs. The search entry is kept in chunks of about 1,000 characters: a commit reads the Section's stored chunks, compares them with its text and writes only the chunks that changed, so a keystroke at the end of a 10,000-character Section rewrites one chunk. In the same session the chunked entry cost what the single-row entry did (the Typing rows below). The Sections row's cost is not the index: `refresh_section_values` runs over every Section of the touched Page on each mutation (ADR-0315, added after `f5395bb4`), and skipping it in the same session brought a Section added to a Page of 1,000 back to about 157 µs. The maximum is the snapshot the pipeline writes after every 1,000 chunks of a document. The pipeline checks a text position against the elements beside it rather than reading the whole text.

Each durable commit also rewrites the edited Section's search entry, which leaves the median as it was and lengthens the tail. A durable commit is almost entirely the flush to the storage medium: F_FULLFSYNC, which macOS needs for a commit to survive a power loss (ADR-0237). The editor may group consecutive keystrokes into one commit (client architecture rule 9; the approved History mockup shows one entry per pause), and typing is designed not to wait for a commit (rule 7).

Adding an attachment costs about 11 ms per 1 MiB part; memory stays flat, as each part is written and dropped. Bridge calls take the Workspace's lock for one part at a time, so other writes wait at most one part's commit.

A stroke's edit is a durable commit of its points, about 1.8 KB here, and of a dozen values; it also counts the board's live elements and points against their caps, which a probe at `aa72dab6` saw add about 1 µs per element: about 6 ms per stroke for the first 200 strokes and 8 ms for the last 200. The maxima are the snapshots after every 1,000 chunks. The process's footprint is mostly the second board's 12 MB of points, held by the document and its recorded Actions; reading a board at its cap, the most one ever crosses to Dart, takes about 34 ms.

An import writes each Section's text before its marks; unmarking every appended run instead took about three minutes for the same files. Most of the import's time and memory is Automerge's rich text: the 200 Pages hold 8,400 Paragraphs with their marks. The Action records the files' names, not their text.

Reopening is mostly Automerge loading the Page's snapshot; with Sections each of the 1,001 Blocks also holds a Paragraph marker, and the replica grew from 2.4 to 3.4 MiB.

Each of the 1,000 Sections is placed after the previous one and before the typing Block's View, so fractional indexing lengthens their sort keys by about one character per five placements: the longest has 204 characters, and all keys together take 104 KB.

### SQLCipher's crypto library

The replica workloads compared on 2026-11-23 at `ddcaa376` (Rust 1.99.1, `rusqlite` 0.42.0 with SQLCipher 4.20.0), alternating Apple's CommonCrypto, which macOS builds now use (ADR-0319), with the vendored OpenSSL 3.6.3 they used before (`--features rusqlite/bundled-sqlcipher-vendored-openssl`), three rounds each. The machine was slower that day than for the rows above under either library, so only the two columns compare.

| Workload | CommonCrypto | Vendored OpenSSL |
| --- | --- | --- |
| Durable typing, per keystroke, median | 3.77, 3.96, 4.12 ms | 3.97, 3.99, 4.13 ms |
| … p99 | 8.87, 9.04, 17.0 ms | 9.94, 11.0, 15.5 ms |
| Reopening the long Page | 42.4, 42.8, 46.2 ms | 39.8, 42.3, 52.6 ms |
| Adding the 256 MiB file whole | 2.51, 2.43, 3.19 s | 3.80, 2.90, 3.69 s |
| Reading it back part by part | 0.31, 0.30, 0.32 s | 0.34, 0.34, 0.33 s |
| Drawing a stroke of 150 points, median | 6.94, 7.98, 8.08 ms | 7.99, 8.67, 9.01 ms |
| Loading the Page and reading its 2,000 strokes | 28.2, 30.7, 32.1 ms | 32.0, 27.0, 27.4 ms |

CommonCrypto is about as fast in every workload and faster at adding a large file; peak memory differs by less than 1 MB.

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

Pipeline at `f5395bb4`, the Sections part, per round:

```text
typing, 10000 keystrokes into one Section, per keystroke: median 58.0 µs, p99 206.9 µs, max 8582.2 µs
Page of 1000 Sections, per Section added at the end: median 207.9 µs, p99 1620.9 µs, max 6151.1 µs
reading that Page's 1000 Views in order: 0.07 ms
the same Page arranged, per Block added at the end up to 2000: median 205.6 µs, p99 761.1 µs, max 14523.2 µs
           115016328  peak memory footprint

typing, 10000 keystrokes into one Section, per keystroke: median 56.1 µs, p99 107.8 µs, max 4705.5 µs
Page of 1000 Sections, per Section added at the end: median 162.8 µs, p99 215.8 µs, max 2302.9 µs
reading that Page's 1000 Views in order: 0.02 ms
the same Page arranged, per Block added at the end up to 2000: median 172.8 µs, p99 248.8 µs, max 4409.8 µs
           110854792  peak memory footprint

typing, 10000 keystrokes into one Section, per keystroke: median 70.0 µs, p99 203.0 µs, max 5785.0 µs
Page of 1000 Sections, per Section added at the end: median 192.1 µs, p99 413.8 µs, max 3093.7 µs
reading that Page's 1000 Views in order: 0.03 ms
the same Page arranged, per Block added at the end up to 2000: median 207.8 µs, p99 354.3 µs, max 6728.8 µs
           113197704  peak memory footprint
```

Pipeline at `386343bf`, the Markdown part, per round:

```text
importing 200 Markdown files (527 KiB) as one Action: 921.3 ms
exporting them again as 201 files: 56.4 ms
           148357720  peak memory footprint

importing 200 Markdown files (527 KiB) as one Action: 889.4 ms
exporting them again as 201 files: 56.1 ms
           146342488  peak memory footprint

importing 200 Markdown files (527 KiB) as one Action: 890.2 ms
exporting them again as 201 files: 56.5 ms
           146276976  peak memory footprint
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

Pipeline at `3d8ee53c`, per round (Typing, Sections and Markdown import, as in the rows above):

```text
typing, 10000 keystrokes into one Section, per keystroke: median 147.3 µs, p99 275.8 µs, max 4131.8 µs
Page of 1000 Sections, per Section added at the end: median 8938.8 µs, p99 28529.3 µs, max 47020.8 µs
importing 200 Markdown files (527 KiB) as one Action: 1560.3 ms
exporting them again as 201 files: 116.7 ms
           146326104  peak memory footprint

typing, 10000 keystrokes into one Section, per keystroke: median 144.2 µs, p99 264.3 µs, max 4041.0 µs
Page of 1000 Sections, per Section added at the end: median 8965.8 µs, p99 18056.2 µs, max 20272.8 µs
importing 200 Markdown files (527 KiB) as one Action: 1891.5 ms
exporting them again as 201 files: 128.6 ms
           146309720  peak memory footprint

typing, 10000 keystrokes into one Section, per keystroke: median 146.3 µs, p99 268.1 µs, max 4149.5 µs
Page of 1000 Sections, per Section added at the end: median 8930.2 µs, p99 18045.5 µs, max 21455.5 µs
importing 200 Markdown files (527 KiB) as one Action: 1746.6 ms
exporting them again as 201 files: 124.4 ms
           147030616  peak memory footprint
```
