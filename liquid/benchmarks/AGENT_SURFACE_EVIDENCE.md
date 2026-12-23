# Liquid agent-surface performance evidence

Observational evidence for the [agent-surface slice](../../PLAN.md), kept under the [evidence convention](../../PERFORMANCE.md#evidence-convention).

## Environment

- Apple M6, 24 GB, macOS 27.0 (26A428).
- Rust 1.99.0, release builds; Flutter 3.47.9 `flutter test` (debug JIT).
- Token streaming observed on 2026-11-12 at commit `aabc5b4c`, through pi, and on 2026-11-16 at commit `cdb7ab01`, through the pinned T3 Code 0.1.9; one run each.
- Thread scrolling observed in the macOS app (1050 × 640 window) while other builds loaded the machine: one profile and one debug run on 2026-12-21 at commit `32d0b7743` (load average about 30), one debug run on 2026-12-23 at commit `df148c6b0` (15 to 23) and one profile run that day at commit `4be7707ee` (25 to 33), the same run as Diagrams.
- Composer typing observed on 2026-12-23 at commit `224361dc8` in the macOS app, one profile run, while other builds loaded the machine (load average about 21).
- Formulas observed on 2026-12-23 at commit `87367c4ae` in the macOS app, one profile run, while other builds loaded the machine (load average about 19).

## Workloads

| Workload | Command | Input | Exclusions |
| --- | --- | --- | --- |
| Token streaming | `META_HARNESS_T3=<pinned t3> /usr/bin/time -l target/release/examples/stream_observe` after `cargo build --release -p liquid_bridge --example stream_observe` | One response of 20,000 text chunks of 16 bytes from a scripted ACP agent, through the pinned T3 Code server, the core and the bridge's event forwarding, which gathers streaming text for 50 ms and merges it as it arrives, to a consumer that takes and confirms each event at once, as Liquid does; 20 samples, each a fresh thread | No model; the Dart isolate and flutter_rust_bridge's transfer to Dart |
| Thread scrolling | `flutter drive --driver=test_driver/integration_test.dart --target=integration_test/chat_scroll_test.dart -d macos --profile` in `liquid/app` (and without `--profile` for debug) | A thread of 150 turns, each a prompt, a reasoning line, five commands, a Markdown reply with a list and a Rust code block, and every third turn an HTML render, shown by the agent shell with the Rust Markdown parser; 400 wheel events of 60 px, one every 16 ms after its frame, 200 up and 200 back; then the same with the last turn running, one event every 50 ms: a reply of 15 text deltas of 59 characters, then a command, repeated; then the first again with three Mermaid flowcharts of six nodes in each of the last ten replies, first shown as code, then drawn, of which at least 20 must be; per event the time until its frame is built, and how far a visible row moved beyond the wheel's distance (`row_drift_px`), how long each frame waited between its vsync and its build (`vsync_to_build_ms`), its build and raster time, and Liquid's own resident memory before and after (`rss_mb`); the run holds off App Nap and fails when that wait exceeds 50 ms at p95 | The Meta-Harness and T3 Code; compositing and presenting the frame; the memory of WebKit's processes |
| Diagrams | `flutter drive --driver=test_driver/integration_test.dart --target=integration_test/diagram_test.dart -d macos --profile` in `liquid/app` | A Markdown file in the Files tab with 20 of the same flowcharts between 80 sentences, first shown as code, then drawn; 300 wheel events of 60 px, 150 down and 150 back, all 20 must be drawn. Then for each of five shapes one label with the longest formula within the limits, and 64 labels that together reach the 5,000 parts of a diagram: how long Liquid holds its thread for one formula (`held_ms`, ten runs) and the frames of a page with a running progress bar while the diagram is drawn | WebKit's own processes; compositing and presenting the frame |
| Composer typing | `flutter drive --driver=test_driver/integration_test.dart --target=integration_test/composer_typing_test.dart -d macos --profile` in `liquid/app` | A prompt of 2,000 lines (headings, prose with marks, a file and a skill, lists, a task, quotes and code blocks) in the rich text composer's field, then in the plain one; 300 characters typed into its middle, one every 30 ms, each delivered as the system's text input delivers it, to the rich field as a change and to the plain one as its whole text; per keystroke the time to apply it, and per frame its build and raster time; the run holds off App Nap and fails when frames wait more than 50 ms at p95 | The keyboard and the system's text input before the app gets the text, the rest of the Chat, and compositing and presenting the frame |
| Formulas | `flutter drive --driver=test_driver/integration_test.dart --target=integration_test/latex_test.dart -d macos --profile` in `liquid/app` | For each of 25 shapes the longest formula within the limits, built ten times; then a message of 200 formulas, once of the longest brackets, once of a short fraction and once of the same text as code blocks, opened and scrolled by 6,000 px in 3 s; per frame its build time, layout included | Compositing and presenting the frame |

## Observations

Token streaming through T3 (`cdb7ab01`): every sample preserved the 20,000 chunks as one 320,000-byte text event, eleven events in all, one of them the turn change a new prompt now announces, with p50 328.981 ms, p95 393.972 ms and max 433.130 ms; peak memory footprint 7.0 MB. The maximum resident set size, 1.05 GB, includes the T3 server the workload starts and stops. T3 joined the path, so the workload changed: the pi record at `aabc5b4c` (p50 13.672 ms, six events, peak memory footprint 8.3 MB) is kept for comparison, not as like-for-like.

Thread scrolling (`4be7707ee`), while a turn streams: in the profile build a wheel event's frame was built after a median 13.4 ms, p95 16.1 ms and max 19.8 ms; frames waited a median 0.09 ms after their vsync, p95 0.60 ms, and built in a median 0.28 ms, p95 2.47 ms, max 7.31 ms over 919 frames. The debug build (`df148c6b0`): event to frame median 13.3 ms, p95 27.9 ms and max 40.9 ms; build median 0.37 ms, p95 11.96 ms, max 31.06 ms over 947 frames. No event moved a visible row beyond the wheel's distance.

Diagrams while scrolling (`4be7707ee`): in a thread no frame of about 920 took over 8 ms to build or raster, neither with the diagrams as code nor with 24 drawn on the way; the longest build was 5.2 ms as code and 4.5 ms drawn. In a Markdown file with 20 diagrams one frame of 717 took over 8 ms as code (raster, 8.6 ms) and one of 723 drawn (build, 9.7 ms). Liquid's memory went from 195 to 207 MB in the thread with drawn diagrams.

Formulas in a diagram (`4be7707ee`): one formula held Liquid's thread for at most 22.4 ms, its median was 5.6 to 6.7 ms for each shape. With 64 formulas at the limit the longest frame took 21.4 ms, as each formula gives the thread back. At `4e97d3dd5`, when one formula could use all 5,000 parts of its diagram, it held the thread for up to 84.5 ms and the longest frame took 81.4 ms.

The workload changed because some runs had shown a p95 of 145 to 195 ms while streaming. The cause was App Nap: with the display off, macOS lowered the app's priority from 54 to 4 some 30 to 75 s after its start, and from then on each frame waited about 180 ms or more between its vsync and its build, while building and rasterizing stayed as fast as before. Repeating the phases in one run with App Nap allowed slowed them at any load, 7 to 39; with App Nap held off, 26 phases in three runs at a load of 20 to 41 all kept a p95 of 15.2 to 17.8 ms. A window in view is not napped.

Thread scrolling (`32d0b7743`), before the workload held off App Nap, while a turn streams: profile event to frame median 15.0 ms, p95 16.7 ms, max 19.3 ms; debug median 14.5 ms, p95 25.4 ms, max 54.7 ms.

Composer typing (`224361dc8`): in the rich text composer a keystroke was applied in a median 0.93 ms, p95 1.55 ms and max 2.70 ms, and frames built in at most 3.69 ms (p95 1.91 ms). In the plain one: median 0.94 ms, p95 2.40 ms, max 6.31 ms, and frames built in at most 28.49 ms (p95 11.05 ms), as it lays out the whole prompt.

Formulas (`87367c4ae`): the longest formula of the slowest shape, brackets nested five deep, built in a median 25.0 ms, max 46.8 ms; no frame of any shape took longer. A message of 200 formulas at the limit opened in frames of at most 35.1 ms and scrolled in frames of a median 21.0 ms, p95 37.7 ms, max 75.1 ms. With 200 short formulas the opening frame took 90.7 ms, with the same text as code blocks 56.8 ms; in four earlier runs the short formulas took 52.9 to 54.7 ms. So that frame comes from the 200 blocks of the message, not from their formulas. Scrolling it built each frame in at most 1.4 ms.

### Raw output

Formulas at `87367c4ae`, profile:

```json
{"letters":{"parts":799,"frame_ms":{"p50":15.215,"p95":26.453,"max":26.453}}}
{"bold":{"parts":799,"frame_ms":{"p50":8.92,"p95":14.788,"max":14.788}}}
{"fractions":{"parts":799,"frame_ms":{"p50":7.652,"p95":41.108,"max":41.108}}}
{"scripts":{"parts":793,"frame_ms":{"p50":5.291,"p95":7.632,"max":7.632}}}
{"brackets":{"parts":799,"frame_ms":{"p50":20.475,"p95":25.143,"max":25.143}}}
{"operators":{"parts":145,"frame_ms":{"p50":1.73,"p95":4.211,"max":4.211}}}
{"accents":{"parts":797,"frame_ms":{"p50":15.364,"p95":17.465,"max":17.465}}}
{"braces":{"parts":799,"frame_ms":{"p50":24.077,"p95":29.35,"max":29.35}}}
{"matrix":{"parts":799,"frame_ms":{"p50":8.411,"p95":12.112,"max":12.112}}}
{"roots 5 deep":{"parts":785,"frame_ms":{"p50":15.702,"p95":22.869,"max":22.869}}}
{"fractions 5 deep":{"parts":799,"frame_ms":{"p50":7.084,"p95":10.981,"max":10.981}}}
{"brackets 5 deep":{"parts":793,"frame_ms":{"p50":25.018,"p95":46.783,"max":46.783}}}
{"scripts 5 deep":{"parts":793,"frame_ms":{"p50":3.428,"p95":6.217,"max":6.217}}}
{"roots 10 deep":{"parts":776,"frame_ms":{"p50":13.728,"p95":22.534,"max":22.534}}}
{"fractions 10 deep":{"parts":780,"frame_ms":{"p50":5.663,"p95":9.461,"max":9.461}}}
{"brackets 10 deep":{"parts":799,"frame_ms":{"p50":22.26,"p95":26.357,"max":26.357}}}
{"scripts 10 deep":{"parts":782,"frame_ms":{"p50":3.39,"p95":5.883,"max":5.883}}}
{"roots 15 deep":{"parts":783,"frame_ms":{"p50":12.964,"p95":14.096,"max":14.096}}}
{"fractions 15 deep":{"parts":794,"frame_ms":{"p50":8.651,"p95":11.164,"max":11.164}}}
{"brackets 15 deep":{"parts":776,"frame_ms":{"p50":22.732,"p95":30.405,"max":30.405}}}
{"scripts 15 deep":{"parts":743,"frame_ms":{"p50":3.282,"p95":5.181,"max":5.181}}}
{"roots 22 deep":{"parts":738,"frame_ms":{"p50":11.239,"p95":17.226,"max":17.226}}}
{"fractions 22 deep":{"parts":713,"frame_ms":{"p50":7.659,"p95":9.581,"max":9.581}}}
{"brackets 22 deep":{"parts":766,"frame_ms":{"p50":21.392,"p95":24.136,"max":24.136}}}
{"scripts 22 deep":{"parts":776,"frame_ms":{"p50":3.394,"p95":4.741,"max":4.741}}}
{"message dense":{"opened_build_ms":{"p50":20.352,"p95":33.03,"max":35.129},"scrolled_build_ms":{"p50":21.01,"p95":37.709,"max":75.084}}}
{"message small":{"opened_build_ms":{"p50":0.093,"p95":0.111,"max":90.706},"scrolled_build_ms":{"p50":0.747,"p95":1.249,"max":1.424}}}
{"message small as code":{"opened_build_ms":{"p50":0.07,"p95":0.132,"max":56.829},"scrolled_build_ms":{"p50":2.03,"p95":2.429,"max":9.797}}}
```

Composer typing at `224361dc8`, profile:

```json
{"lines":2000,"keystrokes":300,"rich":{"edit_ms":{"p50":0.93,"p95":1.548,"max":2.703},"build_ms":{"p50":0.126,"p95":1.913,"max":3.692},"vsync_to_build_ms":{"p50":0.206,"p95":0.725,"max":126.659},"raster_ms":{"p50":0.461,"p95":0.652,"max":2.912}},"plain":{"edit_ms":{"p50":0.938,"p95":2.396,"max":6.305},"build_ms":{"p50":0.153,"p95":11.053,"max":28.485},"vsync_to_build_ms":{"p50":0.125,"p95":0.667,"max":17.721},"raster_ms":{"p50":0.51,"p95":0.997,"max":5.189}}}
```

Thread scrolling at `4be7707ee`, profile, without and with a streaming turn, then with diagrams as code and drawn:

```json
{"turns":150,"items":1250,"html_renders":50,"stream_events":0,"wheel_events":400,"wheel_delta_px":60.0,"farthest_px":12030.0,"event_to_frame_built_ms":{"p50":13.511,"p95":15.499,"max":20.266},"vsync_to_build_ms":{"p50":0.084,"p95":0.59,"max":10.866},"build_ms":{"p50":0.2,"p95":1.438,"max":9.156},"raster_ms":{"p50":0.964,"p95":1.234,"max":3.565},"build_over_8_ms":1,"raster_over_8_ms":0,"frames":915,"row_drift_px":{"p50":0.0,"p95":0.0,"max":0.0,"moved_events":0},"rss_mb":[218,217]}
{"turns":150,"items":1250,"html_renders":50,"stream_events":266,"wheel_events":400,"wheel_delta_px":60.0,"farthest_px":15088.0,"event_to_frame_built_ms":{"p50":13.401,"p95":16.076,"max":19.784},"vsync_to_build_ms":{"p50":0.09,"p95":0.597,"max":10.731},"build_ms":{"p50":0.277,"p95":2.467,"max":7.313},"raster_ms":{"p50":0.947,"p95":1.227,"max":2.199},"build_over_8_ms":0,"raster_over_8_ms":0,"frames":919,"row_drift_px":{"p50":0.0,"p95":0.0,"max":0.0,"moved_events":0},"rss_mb":[215,198]}
{"turns":150,"items":1250,"html_renders":50,"stream_events":0,"wheel_events":400,"wheel_delta_px":60.0,"farthest_px":12000.0,"event_to_frame_built_ms":{"p50":13.417,"p95":15.43,"max":17.546},"vsync_to_build_ms":{"p50":0.088,"p95":0.592,"max":8.592},"build_ms":{"p50":0.162,"p95":0.915,"max":5.232},"raster_ms":{"p50":0.878,"p95":1.209,"max":2.903},"build_over_8_ms":0,"raster_over_8_ms":0,"frames":926,"row_drift_px":{"p50":0.0,"p95":0.0,"max":0.0,"moved_events":0},"rss_mb":[193,192]}
{"turns":150,"items":1250,"html_renders":50,"stream_events":0,"wheel_events":400,"wheel_delta_px":60.0,"farthest_px":12000.0,"event_to_frame_built_ms":{"p50":11.954,"p95":14.677,"max":17.721},"vsync_to_build_ms":{"p50":0.091,"p95":0.603,"max":34.792},"build_ms":{"p50":0.196,"p95":1.037,"max":4.486},"raster_ms":{"p50":0.91,"p95":1.3,"max":3.814},"build_over_8_ms":0,"raster_over_8_ms":0,"frames":920,"row_drift_px":{"p50":0.0,"p95":0.0,"max":0.0,"moved_events":0},"rss_mb":[195,207],"diagrams":24}
```

Thread scrolling at `df148c6b0`, debug, without and with a streaming turn, then with diagrams:

```json
{"turns":150,"items":1250,"html_renders":50,"wheel_events":400,"wheel_delta_px":60.0,"stream_events":0,"farthest_px":12030.0,"event_to_frame_built_ms":{"p50":13.42,"p95":20.355,"max":57.27},"vsync_to_build_ms":{"p50":0.091,"p95":0.64,"max":290.286},"build_ms":{"p50":0.42,"p95":4.847,"max":17.387},"raster_ms":{"p50":0.834,"p95":1.091,"max":3.57},"row_drift_px":{"p50":0.0,"p95":0.0,"max":0.0,"moved_events":0},"frames":919,"rss_mb":[490,495]}
{"turns":150,"items":1250,"html_renders":50,"wheel_events":400,"wheel_delta_px":60.0,"stream_events":277,"farthest_px":12672.0,"event_to_frame_built_ms":{"p50":13.34,"p95":27.908,"max":40.921},"vsync_to_build_ms":{"p50":0.092,"p95":2.761,"max":241.646},"build_ms":{"p50":0.373,"p95":11.964,"max":31.059},"raster_ms":{"p50":0.849,"p95":1.049,"max":2.69},"row_drift_px":{"p50":0.0,"p95":0.0,"max":0.0,"moved_events":0},"frames":947,"rss_mb":[495,532]}
{"turns":150,"items":1250,"html_renders":50,"wheel_events":400,"wheel_delta_px":60.0,"stream_events":0,"farthest_px":12000.0,"event_to_frame_built_ms":{"p50":11.694,"p95":17.674,"max":29.372},"vsync_to_build_ms":{"p50":0.086,"p95":1.846,"max":281.675},"build_ms":{"p50":0.313,"p95":3.126,"max":18.315},"raster_ms":{"p50":0.815,"p95":1.017,"max":4.928},"row_drift_px":{"p50":0.0,"p95":0.0,"max":0.0,"moved_events":0},"frames":918,"rss_mb":[542,544],"diagrams":24}
```

Diagrams at `4be7707ee`, profile:

```json
{"file_scroll_text":{"wheel_events":300,"wheel_delta_px":60.0,"farthest_px":6496.0,"event_to_frame_built_ms":{"p50":14.172,"p95":15.915,"max":16.864},"vsync_to_build_ms":{"p50":0.084,"p95":0.587,"max":2.065},"build_ms":{"p50":0.09,"p95":0.929,"max":2.661},"raster_ms":{"p50":0.43,"p95":0.753,"max":8.601},"build_over_8_ms":0,"raster_over_8_ms":1,"frames":717,"diagrams":0}}
{"file_scroll_mermaid":{"wheel_events":300,"wheel_delta_px":60.0,"farthest_px":7036.0,"event_to_frame_built_ms":{"p50":6.569,"p95":8.54,"max":14.849},"vsync_to_build_ms":{"p50":0.074,"p95":0.582,"max":41.553},"build_ms":{"p50":0.091,"p95":1.033,"max":9.743},"raster_ms":{"p50":0.414,"p95":0.593,"max":1.807},"build_over_8_ms":1,"raster_over_8_ms":0,"frames":723,"diagrams":20}}
{"formulas_fractions_1":{"terms":56,"length":898,"held_ms":{"p50":5.587,"p95":8.176,"max":8.176},"shown_after_ms":240,"longest_frame_ms":{"p50":0.552,"p95":2.033,"max":17.08},"vsync_to_build_ms":{"p50":0.085,"p95":0.586,"max":16.651},"build_ms":{"p50":0.146,"p95":0.194,"max":2.799},"raster_ms":{"p50":0.286,"p95":0.97,"max":3.274},"build_over_8_ms":0,"raster_over_8_ms":0,"frames":137,"refused":[]}}
{"formulas_fractions_64":{"terms":5,"length":82,"held_ms":{"p50":0.62,"p95":0.718,"max":5.846},"shown_after_ms":1131,"longest_frame_ms":{"p50":0.538,"p95":1.08,"max":16.734},"vsync_to_build_ms":{"p50":0.078,"p95":0.583,"max":16.104},"build_ms":{"p50":0.142,"p95":0.212,"max":1.285},"raster_ms":{"p50":0.287,"p95":0.336,"max":0.751},"build_over_8_ms":0,"raster_over_8_ms":0,"frames":192,"refused":[]}}
{"formulas_roots_1":{"terms":50,"length":752,"held_ms":{"p50":5.82,"p95":6.532,"max":6.532},"shown_after_ms":176,"longest_frame_ms":{"p50":0.543,"p95":1.068,"max":18.763},"vsync_to_build_ms":{"p50":0.081,"p95":0.585,"max":18.145},"build_ms":{"p50":0.154,"p95":0.183,"max":0.587},"raster_ms":{"p50":0.28,"p95":0.32,"max":1.168},"build_over_8_ms":0,"raster_over_8_ms":0,"frames":129,"refused":[]}}
{"formulas_roots_64":{"terms":5,"length":77,"held_ms":{"p50":0.785,"p95":0.9,"max":2.177},"shown_after_ms":1153,"longest_frame_ms":{"p50":0.535,"p95":1.076,"max":16.753},"vsync_to_build_ms":{"p50":0.077,"p95":0.582,"max":16.138},"build_ms":{"p50":0.141,"p95":0.161,"max":0.995},"raster_ms":{"p50":0.283,"p95":0.329,"max":0.872},"build_over_8_ms":0,"raster_over_8_ms":0,"frames":192,"refused":[]}}
{"formulas_letters_1":{"terms":435,"length":437,"held_ms":{"p50":5.595,"p95":5.883,"max":5.883},"shown_after_ms":120,"longest_frame_ms":{"p50":0.53,"p95":1.076,"max":16.67},"vsync_to_build_ms":{"p50":0.081,"p95":0.579,"max":16.239},"build_ms":{"p50":0.147,"p95":0.169,"max":0.554},"raster_ms":{"p50":0.272,"p95":0.329,"max":2.785},"build_over_8_ms":0,"raster_over_8_ms":0,"frames":126,"refused":[]}}
{"formulas_letters_64":{"terms":75,"length":77,"held_ms":{"p50":1.031,"p95":1.154,"max":3.117},"shown_after_ms":818,"longest_frame_ms":{"p50":0.539,"p95":1.578,"max":21.413},"vsync_to_build_ms":{"p50":0.078,"p95":0.981,"max":20.809},"build_ms":{"p50":0.145,"p95":0.255,"max":3.072},"raster_ms":{"p50":0.284,"p95":0.325,"max":1.07},"build_over_8_ms":0,"raster_over_8_ms":0,"frames":170,"refused":[]}}
{"formulas_scripts_1":{"terms":88,"length":442,"held_ms":{"p50":6.679,"p95":13.702,"max":13.702},"shown_after_ms":119,"longest_frame_ms":{"p50":0.529,"p95":1.023,"max":13.83},"vsync_to_build_ms":{"p50":0.079,"p95":0.577,"max":13.102},"build_ms":{"p50":0.145,"p95":0.166,"max":3.391},"raster_ms":{"p50":0.271,"p95":0.306,"max":0.593},"build_over_8_ms":0,"raster_over_8_ms":0,"frames":125,"refused":[]}}
{"formulas_scripts_64":{"terms":8,"length":42,"held_ms":{"p50":0.512,"p95":0.612,"max":3.249},"shown_after_ms":284,"longest_frame_ms":{"p50":0.546,"p95":1.076,"max":15.844},"vsync_to_build_ms":{"p50":0.08,"p95":0.577,"max":15.149},"build_ms":{"p50":0.149,"p95":0.172,"max":6.909},"raster_ms":{"p50":0.288,"p95":0.335,"max":0.624},"build_over_8_ms":0,"raster_over_8_ms":0,"frames":138,"refused":[]}}
{"formulas_braces_1":{"terms":155,"length":2017,"held_ms":{"p50":6.379,"p95":22.442,"max":22.442},"shown_after_ms":157,"longest_frame_ms":{"p50":0.507,"p95":1.009,"max":15.115},"vsync_to_build_ms":{"p50":0.074,"p95":0.573,"max":14.525},"build_ms":{"p50":0.136,"p95":0.159,"max":1.424},"raster_ms":{"p50":0.266,"p95":0.31,"max":0.477},"build_over_8_ms":0,"raster_over_8_ms":0,"frames":125,"refused":[]}}
{"formulas_braces_64":{"terms":25,"length":327,"held_ms":{"p50":1.11,"p95":2.197,"max":2.795},"shown_after_ms":1025,"longest_frame_ms":{"p50":0.557,"p95":1.795,"max":19.713},"vsync_to_build_ms":{"p50":0.081,"p95":0.592,"max":19.098},"build_ms":{"p50":0.15,"p95":0.284,"max":3.031},"raster_ms":{"p50":0.293,"p95":0.346,"max":2.368},"build_over_8_ms":0,"raster_over_8_ms":0,"frames":179,"refused":[]}}
```

Thread scrolling at `32d0b7743`, before the workload held off App Nap, profile then debug, each without and with a streaming turn:

```json
{"turns":150,"items":1250,"html_renders":50,"wheel_events":400,"wheel_delta_px":60.0,"stream_events":0,"farthest_px":12030.0,"event_to_frame_built_ms":{"p50":15.036,"p95":15.932,"max":19.92},"build_ms":{"p50":0.141,"p95":0.755,"max":1.496},"raster_ms":{"p50":0.835,"p95":1.061,"max":1.963},"row_drift_px":{"p50":0.0,"p95":0.0,"max":0.0,"moved_events":0},"frames":914}
{"turns":150,"items":1250,"html_renders":50,"wheel_events":400,"wheel_delta_px":60.0,"stream_events":266,"farthest_px":14522.0,"event_to_frame_built_ms":{"p50":14.999,"p95":16.719,"max":19.279},"build_ms":{"p50":0.155,"p95":1.828,"max":4.43},"raster_ms":{"p50":0.949,"p95":1.09,"max":1.685},"row_drift_px":{"p50":0.0,"p95":0.0,"max":0.0,"moved_events":0},"frames":915}
{"turns":150,"items":1250,"html_renders":50,"wheel_events":400,"wheel_delta_px":60.0,"stream_events":0,"farthest_px":12030.0,"event_to_frame_built_ms":{"p50":14.395,"p95":20.158,"max":47.826},"build_ms":{"p50":0.424,"p95":4.306,"max":11.663},"raster_ms":{"p50":0.855,"p95":1.107,"max":2.038},"row_drift_px":{"p50":0.0,"p95":0.0,"max":0.0,"moved_events":0},"frames":915}
{"turns":150,"items":1250,"html_renders":50,"wheel_events":400,"wheel_delta_px":60.0,"stream_events":274,"farthest_px":12624.0,"event_to_frame_built_ms":{"p50":14.49,"p95":25.444,"max":54.659},"build_ms":{"p50":0.363,"p95":10.145,"max":44.697},"raster_ms":{"p50":0.848,"p95":1.069,"max":1.504},"row_drift_px":{"p50":0.0,"p95":0.0,"max":0.0,"moved_events":0},"frames":937}
```

Token streaming at `cdb7ab01`, through T3:

```json
{"samples_elapsed_ms":[433.13,393.972,371.166,326.582,335.498,350.02,334.566,323.555,328.981,324.443,319.061,326.139,325.167,322.019,355.704,330.637,318.534,337.948,323.49,343.864],"events":11,"delta_events":1,"largest_delta_bytes":320000}
{"summary":"stream","chunks_in":20000,"chunk_bytes":16,"samples":20,"p50_ms":328.981,"p95_ms":393.972,"max_ms":433.130}
```

Token streaming at `aabc5b4c`, through pi:

```json
{"samples_elapsed_ms":[17.288,14.452,13.606,13.672,13.455,13.656,13.286,13.897,13.593,13.761,13.592,13.591,13.74,13.86,13.502,13.8,13.587,13.933,13.722,14.206],"events":6,"delta_events":1,"largest_delta_bytes":320000}
{"summary":"stream","deltas_in":20000,"delta_bytes":16,"samples":20,"p50_ms":13.672,"p95_ms":14.452,"max_ms":17.288}
```
