# Liquid agent-surface performance evidence

Observational evidence for the [agent-surface slice](../../PLAN.md), kept under the [evidence convention](../../PERFORMANCE.md#evidence-convention).

## Environment

- Apple M6, 24 GB, macOS 27.0 (26A428).
- Rust 1.99.0, release builds; Flutter 3.47.9 `flutter test` (debug JIT).
- Token streaming observed on 2026-11-12 at commit `aabc5b4c`, through pi, and on 2026-11-16 at commit `cdb7ab01`, through the pinned T3 Code 0.1.9; one run each.
- Thread scrolling observed on 2026-12-20 at commit `4d078d54f` and on 2026-12-21 at commit `32d0b7743` in the macOS app (1080p display, 1050 × 640 window), one profile and one debug run each; on 2026-12-21 other builds loaded the machine (load average about 30).

## Workloads

| Workload | Command | Input | Exclusions |
| --- | --- | --- | --- |
| Token streaming | `META_HARNESS_T3=<pinned t3> /usr/bin/time -l target/release/examples/stream_observe` after `cargo build --release -p liquid_bridge --example stream_observe` | One response of 20,000 text chunks of 16 bytes from a scripted ACP agent, through the pinned T3 Code server, the core and the bridge's event forwarding, which gathers streaming text for 50 ms and merges it as it arrives, to a consumer that takes and confirms each event at once, as Liquid does; 20 samples, each a fresh thread | No model; the Dart isolate and flutter_rust_bridge's transfer to Dart |
| Thread scrolling | `flutter drive --driver=test_driver/integration_test.dart --target=integration_test/chat_scroll_test.dart -d macos --profile` in `liquid/app` (and without `--profile` for debug) | A thread of 150 turns, each a prompt, a reasoning line, five commands, a Markdown reply with a list and a Rust code block, and every third turn an HTML render, shown by the agent shell with the Rust Markdown parser; 400 wheel events of 60 px, one every 16 ms after its frame, 200 up and 200 back; then the same with the last turn running, one event every 50 ms: a reply of 15 text deltas of 59 characters, then a command, repeated; per event the time until its frame is built, and how far a visible row moved beyond the wheel's distance (`row_drift_px`), and each frame's build and raster time | The Meta-Harness and T3 Code; compositing and presenting the frame |

## Observations

Token streaming through T3 (`cdb7ab01`): every sample preserved the 20,000 chunks as one 320,000-byte text event, eleven events in all, one of them the turn change a new prompt now announces, with p50 328.981 ms, p95 393.972 ms and max 433.130 ms; peak memory footprint 7.0 MB. The maximum resident set size, 1.05 GB, includes the T3 server the workload starts and stops. T3 joined the path, so the workload changed: the pi record at `aabc5b4c` (p50 13.672 ms, six events, peak memory footprint 8.3 MB) is kept for comparison, not as like-for-like.

Thread scrolling (`32d0b7743`), while a turn streams: in the profile build a wheel event's frame was built after a median 15.0 ms, p95 16.7 ms and max 19.3 ms; frames built in a median 0.15 ms, p95 1.83 ms, max 4.43 ms over 915 frames. The debug build: event to frame median 14.5 ms, p95 25.4 ms and max 54.7 ms; build median 0.36 ms, p95 10.14 ms, max 44.70 ms over 937 frames. No event moved a visible row beyond the wheel's distance; before the list held the row being read, 31 wheel events did in the profile build, by up to 670 px, at the same frame cost. Without a stream the numbers match `4d078d54f`.

Thread scrolling (`4d078d54f`): in the profile build a wheel event's frame was built after a median 14.9 ms, p95 16.6 ms and max 29.7 ms, including the wait for the next 60 Hz vsync; frames built in a median 0.13 ms, p95 0.70 ms, max 1.83 ms and rasterized in a median 0.75 ms, p95 1.01 ms, max 2.68 ms over 917 frames. The debug build: event to frame median 15.2 ms, p95 20.5 ms, max 47.4 ms; build median 0.44 ms, p95 4.12 ms, max 19.1 ms; raster median 0.79 ms, p95 1.07 ms, max 2.91 ms over 926 frames.

### Raw output

Thread scrolling at `32d0b7743`, profile then debug, each without and with a streaming turn:

```json
{"turns":150,"items":1250,"html_renders":50,"wheel_events":400,"wheel_delta_px":60.0,"stream_events":0,"farthest_px":12030.0,"event_to_frame_built_ms":{"p50":15.036,"p95":15.932,"max":19.92},"build_ms":{"p50":0.141,"p95":0.755,"max":1.496},"raster_ms":{"p50":0.835,"p95":1.061,"max":1.963},"row_drift_px":{"p50":0.0,"p95":0.0,"max":0.0,"moved_events":0},"frames":914}
{"turns":150,"items":1250,"html_renders":50,"wheel_events":400,"wheel_delta_px":60.0,"stream_events":266,"farthest_px":14522.0,"event_to_frame_built_ms":{"p50":14.999,"p95":16.719,"max":19.279},"build_ms":{"p50":0.155,"p95":1.828,"max":4.43},"raster_ms":{"p50":0.949,"p95":1.09,"max":1.685},"row_drift_px":{"p50":0.0,"p95":0.0,"max":0.0,"moved_events":0},"frames":915}
{"turns":150,"items":1250,"html_renders":50,"wheel_events":400,"wheel_delta_px":60.0,"stream_events":0,"farthest_px":12030.0,"event_to_frame_built_ms":{"p50":14.395,"p95":20.158,"max":47.826},"build_ms":{"p50":0.424,"p95":4.306,"max":11.663},"raster_ms":{"p50":0.855,"p95":1.107,"max":2.038},"row_drift_px":{"p50":0.0,"p95":0.0,"max":0.0,"moved_events":0},"frames":915}
{"turns":150,"items":1250,"html_renders":50,"wheel_events":400,"wheel_delta_px":60.0,"stream_events":274,"farthest_px":12624.0,"event_to_frame_built_ms":{"p50":14.49,"p95":25.444,"max":54.659},"build_ms":{"p50":0.363,"p95":10.145,"max":44.697},"raster_ms":{"p50":0.848,"p95":1.069,"max":1.504},"row_drift_px":{"p50":0.0,"p95":0.0,"max":0.0,"moved_events":0},"frames":937}
```

Thread scrolling at `4d078d54f`, before the workload streamed, profile then debug:

```json
{"turns":150,"items":1250,"html_renders":50,"wheel_events":400,"wheel_delta_px":60.0,"farthest_px":12000.0,"event_to_frame_built_ms":{"p50":14.903,"p95":16.622,"max":29.675},"build_ms":{"p50":0.128,"p95":0.704,"max":1.832},"raster_ms":{"p50":0.753,"p95":1.005,"max":2.681},"frames":917}
{"turns":150,"items":1250,"html_renders":50,"wheel_events":400,"wheel_delta_px":60.0,"farthest_px":12000.0,"event_to_frame_built_ms":{"p50":15.219,"p95":20.488,"max":47.448},"build_ms":{"p50":0.444,"p95":4.123,"max":19.122},"raster_ms":{"p50":0.792,"p95":1.068,"max":2.905},"frames":926}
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
