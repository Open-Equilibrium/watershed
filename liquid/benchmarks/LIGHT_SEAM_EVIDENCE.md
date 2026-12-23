# Liquid Light seam performance evidence

Observational evidence for scrolling past many [Light seams](../../docs/design/guidelines.md#light-seam), kept under the [evidence convention](../../PERFORMANCE.md#evidence-convention). No threshold applies.

## Environment

- Apple M6, macOS 27.0, 60 Hz display, Flutter 3.47.9 profile build.
- One run each on 2026-12-23 while other jobs ran on the same Mac: Light seams at `047e6ae1f`, former marks (tint and underline) at `d5e82350b`.

## Workload

`flutter drive --driver=test_driver/integration_test.dart --target=integration_test/seam_scroll_test.dart -d macos --profile` in `liquid/app`: a Page of 500 text Blocks and a Page with one Table of 500 rows, each without marks and with every Block or every row's Name cell marked; 400 wheel events of 60 px, one every 16 ms after its frame, 200 down and 200 back. New seams run their light as they scroll into view. Excludes Rust, disk and sync, since the Workspace is a fake.

## Observations

Milliseconds, p50 / p95 / max.

| Thing | Marks | Event to frame built | Build | Raster |
| --- | --- | --- | --- | --- |
| Page | no marks | 14.57 / 16.12 / 18.02 | 0.35 / 0.45 / 3.23 | 0.52 / 0.61 / 3.55 |
| Page | 500 Light seams | 14.89 / 16.03 / 20.28 | 0.41 / 0.57 / 5.05 | 0.75 / 0.97 / 3.18 |
| Page | 500 former marks | 14.55 / 16.34 / 22.16 | 0.53 / 1.08 / 10.71 | 0.89 / 1.04 / 2.62 |
| Page | no marks, former build | 14.78 / 16.26 / 26.75 | 0.45 / 0.73 / 9.65 | 0.67 / 0.86 / 5.61 |
| Table | no marks | 14.72 / 16.58 / 19.37 | 0.10 / 0.83 / 3.00 | 0.70 / 1.03 / 1.35 |
| Table | 500 Light seams | 14.65 / 16.50 / 17.49 | 0.10 / 0.84 / 4.04 | 0.88 / 1.07 / 2.34 |
| Table | 500 former marks | 14.54 / 16.92 / 20.05 | 0.15 / 1.40 / 6.23 | 1.05 / 1.41 / 6.60 |
| Table | no marks, former build | 14.62 / 16.53 / 21.49 | 0.13 / 1.27 / 6.42 | 0.94 / 1.17 / 2.20 |

500 seams add up to 0.4 ms of raster time at p95 against the same Page without marks and nothing measurable from event to frame. The former marks measured no faster; that run was slower without marks too, so the two builds compare only roughly.

### Raw output

```json
{"light_seams":{"page_plain":{"things":500,"wheel_events":400,"wheel_delta_px":60.0,"farthest_px":12000.0,"event_to_frame_built_ms":{"p50":14.575,"p95":16.123,"max":18.015},"vsync_to_build_ms":{"p50":0.05,"p95":0.555,"max":10.617},"build_ms":{"p50":0.349,"p95":0.447,"max":3.229},"raster_ms":{"p50":0.52,"p95":0.612,"max":3.552},"frames":916},"page_marked":{"things":500,"wheel_events":400,"wheel_delta_px":60.0,"farthest_px":12000.0,"event_to_frame_built_ms":{"p50":14.887,"p95":16.034,"max":20.28},"vsync_to_build_ms":{"p50":0.052,"p95":0.56,"max":0.862},"build_ms":{"p50":0.414,"p95":0.571,"max":5.046},"raster_ms":{"p50":0.748,"p95":0.967,"max":3.184},"frames":915},"table_plain":{"things":500,"wheel_events":400,"wheel_delta_px":60.0,"farthest_px":12000.0,"event_to_frame_built_ms":{"p50":14.717,"p95":16.578,"max":19.371},"vsync_to_build_ms":{"p50":0.068,"p95":0.579,"max":0.65},"build_ms":{"p50":0.098,"p95":0.828,"max":2.999},"raster_ms":{"p50":0.702,"p95":1.026,"max":1.353},"frames":916},"table_marked":{"things":500,"wheel_events":400,"wheel_delta_px":60.0,"farthest_px":12000.0,"event_to_frame_built_ms":{"p50":14.646,"p95":16.496,"max":17.486},"vsync_to_build_ms":{"p50":0.06,"p95":0.566,"max":0.714},"build_ms":{"p50":0.101,"p95":0.837,"max":4.036},"raster_ms":{"p50":0.879,"p95":1.071,"max":2.339},"frames":915}},"former_marks":{"page_plain":{"things":500,"wheel_events":400,"wheel_delta_px":60.0,"farthest_px":12000.0,"event_to_frame_built_ms":{"p50":14.777,"p95":16.262,"max":26.749},"vsync_to_build_ms":{"p50":0.088,"p95":0.586,"max":12.608},"build_ms":{"p50":0.448,"p95":0.726,"max":9.646},"raster_ms":{"p50":0.666,"p95":0.865,"max":5.609},"frames":923},"page_marked":{"things":500,"wheel_events":400,"wheel_delta_px":60.0,"farthest_px":12000.0,"event_to_frame_built_ms":{"p50":14.546,"p95":16.335,"max":22.158},"vsync_to_build_ms":{"p50":0.083,"p95":0.584,"max":2.483},"build_ms":{"p50":0.527,"p95":1.082,"max":10.71},"raster_ms":{"p50":0.888,"p95":1.039,"max":2.625},"frames":917},"table_plain":{"things":500,"wheel_events":400,"wheel_delta_px":60.0,"farthest_px":12000.0,"event_to_frame_built_ms":{"p50":14.617,"p95":16.533,"max":21.492},"vsync_to_build_ms":{"p50":0.081,"p95":0.584,"max":6.545},"build_ms":{"p50":0.132,"p95":1.272,"max":6.417},"raster_ms":{"p50":0.941,"p95":1.168,"max":2.197},"frames":916},"table_marked":{"things":500,"wheel_events":400,"wheel_delta_px":60.0,"farthest_px":12000.0,"event_to_frame_built_ms":{"p50":14.544,"p95":16.924,"max":20.053},"vsync_to_build_ms":{"p50":0.086,"p95":0.585,"max":7.484},"build_ms":{"p50":0.153,"p95":1.396,"max":6.231},"raster_ms":{"p50":1.05,"p95":1.409,"max":6.597},"frames":920}}}
```
