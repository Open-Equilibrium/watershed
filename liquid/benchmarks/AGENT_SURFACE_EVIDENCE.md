# Liquid agent-surface performance evidence

Observational evidence for the [agent-surface slice](../../PLAN.md), kept under the [evidence convention](../../PERFORMANCE.md#evidence-convention).

## Environment

- Apple M6, 24 GB, macOS 27.0 (26A428).
- Rust 1.99.0, release builds; Flutter 3.47.9 `flutter test` (debug JIT).
- Token streaming observed on 2026-11-12 at commit `aabc5b4c`, through pi, and on 2026-11-16 at commit `cdb7ab01`, through the pinned T3 Code 0.1.9; one run each.
- Thread scrolling observed on 2026-12-21 at commit `32d0b7743` and on 2026-12-23 at commit `df148c6b0` in the macOS app (1050 × 640 window), one profile and one debug run each, while other builds loaded the machine (load average about 30, then 15 to 23).
- Composer typing observed on 2026-12-23 at commit `224361dc8` in the macOS app, one profile run, while other builds loaded the machine (load average about 21).

## Workloads

| Workload | Command | Input | Exclusions |
| --- | --- | --- | --- |
| Token streaming | `META_HARNESS_T3=<pinned t3> /usr/bin/time -l target/release/examples/stream_observe` after `cargo build --release -p liquid_bridge --example stream_observe` | One response of 20,000 text chunks of 16 bytes from a scripted ACP agent, through the pinned T3 Code server, the core and the bridge's event forwarding, which gathers streaming text for 50 ms and merges it as it arrives, to a consumer that takes and confirms each event at once, as Liquid does; 20 samples, each a fresh thread | No model; the Dart isolate and flutter_rust_bridge's transfer to Dart |
| Thread scrolling | `flutter drive --driver=test_driver/integration_test.dart --target=integration_test/chat_scroll_test.dart -d macos --profile` in `liquid/app` (and without `--profile` for debug) | A thread of 150 turns, each a prompt, a reasoning line, five commands, a Markdown reply with a list and a Rust code block, and every third turn an HTML render, shown by the agent shell with the Rust Markdown parser; 400 wheel events of 60 px, one every 16 ms after its frame, 200 up and 200 back; then the same with the last turn running, one event every 50 ms: a reply of 15 text deltas of 59 characters, then a command, repeated; then the first again with three Mermaid flowcharts of six nodes in each of the last ten replies, of which at least 20 must be drawn; per event the time until its frame is built, and how far a visible row moved beyond the wheel's distance (`row_drift_px`), how long each frame waited between its vsync and its build (`vsync_to_build_ms`), its build and raster time, and Liquid's own resident memory before and after (`rss_mb`); the run holds off App Nap and fails when that wait exceeds 50 ms at p95 | The Meta-Harness and T3 Code; compositing and presenting the frame; the memory of WebKit's processes |
| Composer typing | `flutter drive --driver=test_driver/integration_test.dart --target=integration_test/composer_typing_test.dart -d macos --profile` in `liquid/app` | A prompt of 2,000 lines (headings, prose with marks, a file and a skill, lists, a task, quotes and code blocks) in the rich text composer's field, then in the plain one; 300 characters typed into its middle, one every 30 ms, each delivered as the system's text input delivers it, to the rich field as a change and to the plain one as its whole text; per keystroke the time to apply it, and per frame its build and raster time; the run holds off App Nap and fails when frames wait more than 50 ms at p95 | The keyboard and the system's text input before the app gets the text, the rest of the Chat, and compositing and presenting the frame |

## Observations

Token streaming through T3 (`cdb7ab01`): every sample preserved the 20,000 chunks as one 320,000-byte text event, eleven events in all, one of them the turn change a new prompt now announces, with p50 328.981 ms, p95 393.972 ms and max 433.130 ms; peak memory footprint 7.0 MB. The maximum resident set size, 1.05 GB, includes the T3 server the workload starts and stops. T3 joined the path, so the workload changed: the pi record at `aabc5b4c` (p50 13.672 ms, six events, peak memory footprint 8.3 MB) is kept for comparison, not as like-for-like.

Thread scrolling (`df148c6b0`), while a turn streams: in the profile build a wheel event's frame was built after a median 13.6 ms, p95 16.1 ms and max 19.8 ms; frames waited a median 0.08 ms after their vsync, p95 0.59 ms, and built in a median 0.14 ms, p95 2.03 ms, max 7.09 ms over 918 frames. The debug build: event to frame median 13.3 ms, p95 27.9 ms and max 40.9 ms; build median 0.37 ms, p95 11.96 ms, max 31.06 ms over 947 frames. No event moved a visible row beyond the wheel's distance.

With 24 Mermaid diagrams drawn on the way (`df148c6b0`), the profile build needed a median 12.4 ms, p95 14.7 ms and max 17.1 ms from event to frame and at most 2.5 ms to build one; without diagrams 13.7, 15.4 and 19.3 ms, and at most 7.1 ms. No event moved a visible row beyond the wheel's distance. Liquid's memory went from 199 to 212 MB.

The workload changed because some runs had shown a p95 of 145 to 195 ms while streaming. The cause was App Nap: with the display off, macOS lowered the app's priority from 54 to 4 some 30 to 75 s after its start, and from then on each frame waited about 180 ms or more between its vsync and its build, while building and rasterizing stayed as fast as before. Repeating the phases in one run with App Nap allowed slowed them at any load, 7 to 39; with App Nap held off, 26 phases in three runs at a load of 20 to 41 all kept a p95 of 15.2 to 17.8 ms. A window in view is not napped.

Thread scrolling (`32d0b7743`), before the workload held off App Nap, while a turn streams: profile event to frame median 15.0 ms, p95 16.7 ms, max 19.3 ms; debug median 14.5 ms, p95 25.4 ms, max 54.7 ms.

Composer typing (`224361dc8`): in the rich text composer a keystroke was applied in a median 0.93 ms, p95 1.55 ms and max 2.70 ms, and frames built in at most 3.69 ms (p95 1.91 ms). In the plain one: median 0.94 ms, p95 2.40 ms, max 6.31 ms, and frames built in at most 28.49 ms (p95 11.05 ms), as it lays out the whole prompt.

### Raw output

Composer typing at `224361dc8`, profile:

```json
{"lines":2000,"keystrokes":300,"rich":{"edit_ms":{"p50":0.93,"p95":1.548,"max":2.703},"build_ms":{"p50":0.126,"p95":1.913,"max":3.692},"vsync_to_build_ms":{"p50":0.206,"p95":0.725,"max":126.659},"raster_ms":{"p50":0.461,"p95":0.652,"max":2.912}},"plain":{"edit_ms":{"p50":0.938,"p95":2.396,"max":6.305},"build_ms":{"p50":0.153,"p95":11.053,"max":28.485},"vsync_to_build_ms":{"p50":0.125,"p95":0.667,"max":17.721},"raster_ms":{"p50":0.51,"p95":0.997,"max":5.189}}}
```

Thread scrolling at `df148c6b0`, profile then debug, each without and with a streaming turn, then with diagrams:

```json
{"turns":150,"items":1250,"html_renders":50,"wheel_events":400,"wheel_delta_px":60.0,"stream_events":0,"farthest_px":12030.0,"event_to_frame_built_ms":{"p50":13.665,"p95":15.418,"max":19.263},"vsync_to_build_ms":{"p50":0.087,"p95":0.587,"max":12.818},"build_ms":{"p50":0.131,"p95":0.853,"max":7.105},"raster_ms":{"p50":0.797,"p95":1.036,"max":6.487},"row_drift_px":{"p50":0.0,"p95":0.0,"max":0.0,"moved_events":0},"frames":917,"rss_mb":[227,223]}
{"turns":150,"items":1250,"html_renders":50,"wheel_events":400,"wheel_delta_px":60.0,"stream_events":266,"farthest_px":15096.0,"event_to_frame_built_ms":{"p50":13.582,"p95":16.115,"max":19.792},"vsync_to_build_ms":{"p50":0.083,"p95":0.588,"max":30.587},"build_ms":{"p50":0.138,"p95":2.034,"max":7.088},"raster_ms":{"p50":0.808,"p95":1.024,"max":3.208},"row_drift_px":{"p50":0.0,"p95":0.0,"max":0.0,"moved_events":0},"frames":918,"rss_mb":[224,194]}
{"turns":150,"items":1250,"html_renders":50,"wheel_events":400,"wheel_delta_px":60.0,"stream_events":0,"farthest_px":12000.0,"event_to_frame_built_ms":{"p50":12.445,"p95":14.677,"max":17.111},"vsync_to_build_ms":{"p50":0.073,"p95":0.579,"max":31.908},"build_ms":{"p50":0.122,"p95":0.771,"max":2.468},"raster_ms":{"p50":0.745,"p95":0.919,"max":1.354},"row_drift_px":{"p50":0.0,"p95":0.0,"max":0.0,"moved_events":0},"frames":921,"rss_mb":[199,212],"diagrams":24}
{"turns":150,"items":1250,"html_renders":50,"wheel_events":400,"wheel_delta_px":60.0,"stream_events":0,"farthest_px":12030.0,"event_to_frame_built_ms":{"p50":13.42,"p95":20.355,"max":57.27},"vsync_to_build_ms":{"p50":0.091,"p95":0.64,"max":290.286},"build_ms":{"p50":0.42,"p95":4.847,"max":17.387},"raster_ms":{"p50":0.834,"p95":1.091,"max":3.57},"row_drift_px":{"p50":0.0,"p95":0.0,"max":0.0,"moved_events":0},"frames":919,"rss_mb":[490,495]}
{"turns":150,"items":1250,"html_renders":50,"wheel_events":400,"wheel_delta_px":60.0,"stream_events":277,"farthest_px":12672.0,"event_to_frame_built_ms":{"p50":13.34,"p95":27.908,"max":40.921},"vsync_to_build_ms":{"p50":0.092,"p95":2.761,"max":241.646},"build_ms":{"p50":0.373,"p95":11.964,"max":31.059},"raster_ms":{"p50":0.849,"p95":1.049,"max":2.69},"row_drift_px":{"p50":0.0,"p95":0.0,"max":0.0,"moved_events":0},"frames":947,"rss_mb":[495,532]}
{"turns":150,"items":1250,"html_renders":50,"wheel_events":400,"wheel_delta_px":60.0,"stream_events":0,"farthest_px":12000.0,"event_to_frame_built_ms":{"p50":11.694,"p95":17.674,"max":29.372},"vsync_to_build_ms":{"p50":0.086,"p95":1.846,"max":281.675},"build_ms":{"p50":0.313,"p95":3.126,"max":18.315},"raster_ms":{"p50":0.815,"p95":1.017,"max":4.928},"row_drift_px":{"p50":0.0,"p95":0.0,"max":0.0,"moved_events":0},"frames":918,"rss_mb":[542,544],"diagrams":24}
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
