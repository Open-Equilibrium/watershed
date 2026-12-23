# Liquid agent-surface performance evidence

Observational evidence for the [agent-surface slice](../../PLAN.md), kept under the [evidence convention](../../PERFORMANCE.md#evidence-convention).

## Environment

- Apple M6, 24 GB, macOS 27.0 (26A428).
- Rust 1.99.0, release builds; Flutter 3.47.9 `flutter test` (debug JIT).
- Token streaming observed on 2026-11-12 at commit `aabc5b4c`, through pi, and on 2026-11-16 at commit `cdb7ab01`, through the pinned T3 Code 0.1.9; one run each.
- Thread scrolling observed on 2026-12-21 at commit `32d0b7743` and on 2026-12-22 at commit `1f8b5f172` in the macOS app (1050 × 640 window), one profile and one debug run each, while other builds loaded the machine (load average about 30, then 11 to 20); on 2026-12-22 the display was off.
- Composer typing and thread scrolling observed on 2026-12-23 at commit `4265f761b` in the macOS app, one profile run each, and in the same session on `main` at `3626cb718`, while other builds loaded the machine (load average 9 to 18).

## Workloads

| Workload | Command | Input | Exclusions |
| --- | --- | --- | --- |
| Token streaming | `META_HARNESS_T3=<pinned t3> /usr/bin/time -l target/release/examples/stream_observe` after `cargo build --release -p liquid_bridge --example stream_observe` | One response of 20,000 text chunks of 16 bytes from a scripted ACP agent, through the pinned T3 Code server, the core and the bridge's event forwarding, which gathers streaming text for 50 ms and merges it as it arrives, to a consumer that takes and confirms each event at once, as Liquid does; 20 samples, each a fresh thread | No model; the Dart isolate and flutter_rust_bridge's transfer to Dart |
| Thread scrolling | `flutter drive --driver=test_driver/integration_test.dart --target=integration_test/chat_scroll_test.dart -d macos --profile` in `liquid/app` (and without `--profile` for debug) | A thread of 150 turns, each a prompt, a reasoning line, five commands, a Markdown reply with a list and a Rust code block, and every third turn an HTML render, shown by the agent shell with the Rust Markdown parser; 400 wheel events of 60 px, one every 16 ms after its frame, 200 up and 200 back; then the same with the last turn running, one event every 50 ms: a reply of 15 text deltas of 59 characters, then a command, repeated; per event the time until its frame is built, and how far a visible row moved beyond the wheel's distance (`row_drift_px`), how long each frame waited between its vsync and its build (`vsync_to_build_ms`), and its build and raster time; the run holds off App Nap and fails when that wait exceeds 50 ms at p95 | The Meta-Harness and T3 Code; compositing and presenting the frame |
| Composer typing | `flutter drive --driver=test_driver/integration_test.dart --target=integration_test/composer_typing_test.dart -d macos --profile` in `liquid/app` | A prompt of 2,000 lines (headings, prose with marks, a file and a skill, lists, a task, quotes and code blocks) in the rich text composer's field, then in the plain one; 300 characters typed into its middle, one every 30 ms, each delivered as the system's text input delivers it, to the rich field as a change and to the plain one as its whole text; per keystroke the time to apply it, and per frame its build and raster time; the run holds off App Nap and fails when frames wait more than 50 ms at p95 | The keyboard and the system's text input before the app gets the text, the rest of the Chat, and compositing and presenting the frame |

## Observations

Token streaming through T3 (`cdb7ab01`): every sample preserved the 20,000 chunks as one 320,000-byte text event, eleven events in all, one of them the turn change a new prompt now announces, with p50 328.981 ms, p95 393.972 ms and max 433.130 ms; peak memory footprint 7.0 MB. The maximum resident set size, 1.05 GB, includes the T3 server the workload starts and stops. T3 joined the path, so the workload changed: the pi record at `aabc5b4c` (p50 13.672 ms, six events, peak memory footprint 8.3 MB) is kept for comparison, not as like-for-like.

Thread scrolling (`4265f761b`), while a turn streams, profile build: a wheel event's frame was built after a median 13.8 ms, p95 16.1 ms and max 18.1 ms; frames built in a median 0.13 ms, p95 1.98 ms, max 4.72 ms, and rasterized in a median 0.77 ms, p95 1.02 ms, over 915 frames. `main` (`3626cb718`) in the same session: event to frame 14.0, 16.0 and 18.8 ms; build 0.09, 1.58 and 3.12 ms; raster 0.58 and 0.81 ms. No event moved a visible row beyond the wheel's distance.

Thread scrolling (`1f8b5f172`), while a turn streams, debug build: event to frame median 14.0 ms, p95 24.3 ms and max 46.7 ms; build median 0.38 ms, p95 10.47 ms, max 44.61 ms over 946 frames. No event moved a visible row beyond the wheel's distance.

The workload changed because some runs had shown a p95 of 145 to 195 ms while streaming. The cause was App Nap: with the display off, macOS lowered the app's priority from 54 to 4 some 30 to 75 s after its start, and from then on each frame waited about 180 ms or more between its vsync and its build, while building and rasterizing stayed as fast as before. Repeating the phases in one run with App Nap allowed slowed them at any load, 7 to 39; with App Nap held off, 26 phases in three runs at a load of 20 to 41 all kept a p95 of 15.2 to 17.8 ms. A window in view is not napped.

Thread scrolling (`32d0b7743`), before the workload held off App Nap, while a turn streams: profile event to frame median 15.0 ms, p95 16.7 ms, max 19.3 ms; debug median 14.5 ms, p95 25.4 ms, max 54.7 ms.

Composer typing (`4265f761b`): in the rich text composer a keystroke was applied in a median 0.72 ms, p95 0.79 ms and max 1.01 ms, and frames built in at most 2.18 ms (p95 1.07 ms). In the plain one: median 0.68 ms, p95 0.75 ms, max 1.94 ms, and frames built in at most 9.36 ms (p95 6.99 ms), as it lays out the whole prompt. `main` (`3626cb718`) in the same session: rich 0.73, 0.83 and 1.29 ms.

### Raw output

Composer typing at `4265f761b`, profile:

```json
{"lines":2000,"keystrokes":300,"rich":{"edit_ms":{"p50":0.718,"p95":0.793,"max":1.006},"build_ms":{"p50":0.08,"p95":1.072,"max":2.179},"vsync_to_build_ms":{"p50":0.08,"p95":0.588,"max":2.336},"raster_ms":{"p50":0.334,"p95":0.391,"max":1.653}},"plain":{"edit_ms":{"p50":0.675,"p95":0.752,"max":1.935},"build_ms":{"p50":0.093,"p95":6.99,"max":9.362},"vsync_to_build_ms":{"p50":0.133,"p95":0.585,"max":3.837},"raster_ms":{"p50":0.342,"p95":0.7,"max":1.49}}}
```

Thread scrolling at `4265f761b`, then `main` at `3626cb718`, profile, each without and with a streaming turn:

```json
{"turns":150,"items":1250,"html_renders":50,"wheel_events":400,"wheel_delta_px":60.0,"stream_events":0,"farthest_px":12030.0,"event_to_frame_built_ms":{"p50":13.907,"p95":15.686,"max":16.762},"vsync_to_build_ms":{"p50":0.071,"p95":0.576,"max":15.889},"build_ms":{"p50":0.117,"p95":0.786,"max":3.739},"raster_ms":{"p50":0.751,"p95":1.007,"max":4.446},"row_drift_px":{"p50":0.0,"p95":0.0,"max":0.0,"moved_events":0},"frames":917}
{"turns":150,"items":1250,"html_renders":50,"wheel_events":400,"wheel_delta_px":60.0,"stream_events":266,"farthest_px":15088.0,"event_to_frame_built_ms":{"p50":13.75,"p95":16.062,"max":18.129},"vsync_to_build_ms":{"p50":0.073,"p95":0.577,"max":11.654},"build_ms":{"p50":0.128,"p95":1.978,"max":4.72},"raster_ms":{"p50":0.769,"p95":1.015,"max":5.816},"row_drift_px":{"p50":0.0,"p95":0.0,"max":0.0,"moved_events":0},"frames":915}
{"turns":150,"items":1250,"html_renders":50,"wheel_events":400,"wheel_delta_px":60.0,"stream_events":0,"farthest_px":12030.0,"event_to_frame_built_ms":{"p50":14.044,"p95":15.787,"max":17.558},"vsync_to_build_ms":{"p50":0.044,"p95":0.546,"max":9.278},"build_ms":{"p50":0.088,"p95":0.646,"max":1.73},"raster_ms":{"p50":0.577,"p95":0.908,"max":2.36},"row_drift_px":{"p50":0.0,"p95":0.0,"max":0.0,"moved_events":0},"frames":920}
{"turns":150,"items":1250,"html_renders":50,"wheel_events":400,"wheel_delta_px":60.0,"stream_events":266,"farthest_px":14514.0,"event_to_frame_built_ms":{"p50":14.033,"p95":15.982,"max":18.825},"vsync_to_build_ms":{"p50":0.043,"p95":0.55,"max":2.975},"build_ms":{"p50":0.091,"p95":1.584,"max":3.122},"raster_ms":{"p50":0.582,"p95":0.809,"max":1.407},"row_drift_px":{"p50":0.0,"p95":0.0,"max":0.0,"moved_events":0},"frames":921}
```

Thread scrolling at `1f8b5f172`, debug, without and with a streaming turn:

```json
{"turns":150,"items":1250,"html_renders":50,"wheel_events":400,"wheel_delta_px":60.0,"stream_events":0,"farthest_px":12030.0,"event_to_frame_built_ms":{"p50":14.082,"p95":20.397,"max":37.011},"vsync_to_build_ms":{"p50":0.575,"p95":0.694,"max":260.593},"build_ms":{"p50":0.447,"p95":4.846,"max":20.816},"raster_ms":{"p50":0.861,"p95":1.164,"max":2.862},"row_drift_px":{"p50":0.0,"p95":0.0,"max":0.0,"moved_events":0},"frames":922}
{"turns":150,"items":1250,"html_renders":50,"wheel_events":400,"wheel_delta_px":60.0,"stream_events":275,"farthest_px":12712.0,"event_to_frame_built_ms":{"p50":13.997,"p95":24.33,"max":46.689},"vsync_to_build_ms":{"p50":0.568,"p95":1.593,"max":31.607},"build_ms":{"p50":0.378,"p95":10.465,"max":44.606},"raster_ms":{"p50":0.842,"p95":1.082,"max":2.019},"row_drift_px":{"p50":0.0,"p95":0.0,"max":0.0,"moved_events":0},"frames":946}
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
