# Liquid Light seam performance evidence

Observational evidence for scrolling past many [Light seams](../../docs/design/guidelines.md#light-seam), kept under the [evidence convention](../../PERFORMANCE.md#evidence-convention). No threshold applies.

## Environment

- Apple M6, macOS 27.0, 60 Hz display, Flutter 3.47.9 profile build.
- One run each on 2026-12-23 while other jobs ran on the same Mac: Light seams at `763f351c2`, former marks (tint and underline) at `d5e82350b`.

## Workload

`flutter drive --driver=test_driver/integration_test.dart --target=integration_test/seam_scroll_test.dart -d macos --profile` in `liquid/app`: a Page of 500 text Blocks and a Page with one Table of 500 rows, each without marks and with every Block or every row's Name cell marked; 400 wheel events of 60 px, one every 16 ms after its frame, 200 down and 200 back. New seams run their light as they scroll into view. The Column holds 500 lines above 500 seams, 60 render objects under its scroller as a board's card is on a Page (50), and never scrolls to a seam: their lights have all run, or all wait to be seen. After frame is the work between painting and the end of the frame, where waiting places are checked; the build time ends before it. Excludes Rust, disk and sync, since the Workspace is a fake.

## Observations

Milliseconds, p50 / p95 / max.

| Thing | Marks | Event to frame built | Build | Raster | After frame |
| --- | --- | --- | --- | --- | --- |
| Page | no marks | 14.89 / 16.36 / 16.77 | 0.44 / 0.56 / 1.65 | 0.59 / 0.78 / 1.21 | 0.03 / 0.04 / 0.20 |
| Page | 500 Light seams | 14.88 / 16.32 / 17.27 | 0.52 / 0.76 / 2.88 | 0.82 / 1.08 / 2.35 | 0.03 / 0.04 / 0.24 |
| Page | 500 former marks | 14.55 / 16.34 / 22.16 | 0.53 / 1.08 / 10.71 | 0.89 / 1.04 / 2.62 | – |
| Page | no marks, former build | 14.78 / 16.26 / 26.75 | 0.45 / 0.73 / 9.65 | 0.67 / 0.86 / 5.61 | – |
| Table | no marks | 15.19 / 16.75 / 17.32 | 0.12 / 0.94 / 2.73 | 0.74 / 1.04 / 1.81 | 0.02 / 0.04 / 0.33 |
| Table | 500 Light seams | 15.09 / 16.67 / 17.57 | 0.13 / 1.04 / 2.81 | 0.93 / 1.27 / 2.84 | 0.02 / 0.04 / 0.82 |
| Table | 500 former marks | 14.54 / 16.92 / 20.05 | 0.15 / 1.40 / 6.23 | 1.05 / 1.41 / 6.60 | – |
| Table | no marks, former build | 14.62 / 16.53 / 21.49 | 0.13 / 1.27 / 6.42 | 0.94 / 1.17 / 2.20 | – |
| Column | 500 seen seams below the view | 14.96 / 16.76 / 21.09 | 0.10 / 1.65 / 2.78 | 0.37 / 0.51 / 1.89 | 0.01 / 0.03 / 1.51 |
| Column | 500 waiting seams below the view | 14.60 / 16.32 / 19.76 | 0.10 / 1.62 / 2.62 | 0.39 / 0.52 / 2.04 | 0.56 / 0.83 / 3.85 |

Against the same Page or Table without marks, 500 seams change the raster time at p95 by +0.3 and +0.2 ms and event to frame by nothing measurable. The former marks measured no faster; that run was slower without marks too, so the two builds compare only roughly.

500 waiting places first walked all their ancestors in every frame, 1.24 / 3.59 / 23.99 ms after the frame; looking at each shared ancestor once per frame brought that to the last row. A board column starts with 50 cards, so fewer wait in the app.

### Raw output

```json
{"light_seams":{"page_plain":{"things":500,"wheel_events":400,"wheel_delta_px":60.0,"farthest_px":12000.0,"event_to_frame_built_ms":{"p50":14.889,"p95":16.359,"max":16.775},"vsync_to_build_ms":{"p50":0.097,"p95":0.593,"max":5.257},"build_ms":{"p50":0.439,"p95":0.562,"max":1.649},"raster_ms":{"p50":0.587,"p95":0.777,"max":1.207},"after_frame_ms":{"p50":0.028,"p95":0.042,"max":0.196},"frames":916},"page_marked":{"things":500,"wheel_events":400,"wheel_delta_px":60.0,"farthest_px":12000.0,"event_to_frame_built_ms":{"p50":14.876,"p95":16.315,"max":17.27},"vsync_to_build_ms":{"p50":0.093,"p95":0.593,"max":1.15},"build_ms":{"p50":0.523,"p95":0.762,"max":2.884},"raster_ms":{"p50":0.823,"p95":1.08,"max":2.354},"after_frame_ms":{"p50":0.026,"p95":0.042,"max":0.245},"frames":916},"table_plain":{"things":500,"wheel_events":400,"wheel_delta_px":60.0,"farthest_px":12000.0,"event_to_frame_built_ms":{"p50":15.186,"p95":16.751,"max":17.321},"vsync_to_build_ms":{"p50":0.57,"p95":0.594,"max":1.944},"build_ms":{"p50":0.119,"p95":0.943,"max":2.73},"raster_ms":{"p50":0.74,"p95":1.043,"max":1.808},"after_frame_ms":{"p50":0.018,"p95":0.041,"max":0.331},"frames":921},"table_marked":{"things":500,"wheel_events":400,"wheel_delta_px":60.0,"farthest_px":12000.0,"event_to_frame_built_ms":{"p50":15.089,"p95":16.667,"max":17.573},"vsync_to_build_ms":{"p50":0.569,"p95":0.596,"max":1.662},"build_ms":{"p50":0.13,"p95":1.04,"max":2.81},"raster_ms":{"p50":0.926,"p95":1.267,"max":2.843},"after_frame_ms":{"p50":0.018,"p95":0.042,"max":0.816},"frames":916},"below_seen":{"things":500,"wheel_events":400,"wheel_delta_px":60.0,"farthest_px":12000.0,"event_to_frame_built_ms":{"p50":14.955,"p95":16.761,"max":21.091},"vsync_to_build_ms":{"p50":0.564,"p95":0.59,"max":1.316},"build_ms":{"p50":0.095,"p95":1.654,"max":2.778},"raster_ms":{"p50":0.369,"p95":0.512,"max":1.889},"after_frame_ms":{"p50":0.014,"p95":0.031,"max":1.506},"frames":914},"below_waiting":{"things":500,"wheel_events":400,"wheel_delta_px":60.0,"farthest_px":12000.0,"event_to_frame_built_ms":{"p50":14.599,"p95":16.316,"max":19.757},"vsync_to_build_ms":{"p50":0.083,"p95":0.587,"max":0.834},"build_ms":{"p50":0.099,"p95":1.622,"max":2.616},"raster_ms":{"p50":0.392,"p95":0.522,"max":2.04},"after_frame_ms":{"p50":0.563,"p95":0.832,"max":3.854},"frames":916}},"former_marks":{"page_plain":{"things":500,"wheel_events":400,"wheel_delta_px":60.0,"farthest_px":12000.0,"event_to_frame_built_ms":{"p50":14.777,"p95":16.262,"max":26.749},"vsync_to_build_ms":{"p50":0.088,"p95":0.586,"max":12.608},"build_ms":{"p50":0.448,"p95":0.726,"max":9.646},"raster_ms":{"p50":0.666,"p95":0.865,"max":5.609},"frames":923},"page_marked":{"things":500,"wheel_events":400,"wheel_delta_px":60.0,"farthest_px":12000.0,"event_to_frame_built_ms":{"p50":14.546,"p95":16.335,"max":22.158},"vsync_to_build_ms":{"p50":0.083,"p95":0.584,"max":2.483},"build_ms":{"p50":0.527,"p95":1.082,"max":10.71},"raster_ms":{"p50":0.888,"p95":1.039,"max":2.625},"frames":917},"table_plain":{"things":500,"wheel_events":400,"wheel_delta_px":60.0,"farthest_px":12000.0,"event_to_frame_built_ms":{"p50":14.617,"p95":16.533,"max":21.492},"vsync_to_build_ms":{"p50":0.081,"p95":0.584,"max":6.545},"build_ms":{"p50":0.132,"p95":1.272,"max":6.417},"raster_ms":{"p50":0.941,"p95":1.168,"max":2.197},"frames":916},"table_marked":{"things":500,"wheel_events":400,"wheel_delta_px":60.0,"farthest_px":12000.0,"event_to_frame_built_ms":{"p50":14.544,"p95":16.924,"max":20.053},"vsync_to_build_ms":{"p50":0.086,"p95":0.585,"max":7.484},"build_ms":{"p50":0.153,"p95":1.396,"max":6.231},"raster_ms":{"p50":1.05,"p95":1.409,"max":6.597},"frames":920}}}
```
