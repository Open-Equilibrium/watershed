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

### Raw output

```json
{"light_seams":{"page_plain":{"things":500,"wheel_events":400,"wheel_delta_px":60.0,"farthest_px":12000.0,"event_to_frame_built_ms":{"p50":14.896,"p95":16.471,"max":31.342},"vsync_to_build_ms":{"p50":0.115,"p95":0.598,"max":15.567},"build_ms":{"p50":0.502,"p95":0.686,"max":3.046},"raster_ms":{"p50":0.565,"p95":0.744,"max":1.161},"after_frame_ms":{"p50":0.052,"p95":0.091,"max":0.488},"frames":920},"page_marked":{"things":500,"wheel_events":400,"wheel_delta_px":60.0,"farthest_px":12000.0,"event_to_frame_built_ms":{"p50":14.829,"p95":16.201,"max":16.865},"vsync_to_build_ms":{"p50":0.083,"p95":0.588,"max":0.651},"build_ms":{"p50":0.578,"p95":0.741,"max":3.064},"raster_ms":{"p50":0.784,"p95":0.963,"max":5.299},"after_frame_ms":{"p50":0.054,"p95":0.086,"max":0.442},"frames":922},"table_plain":{"things":500,"wheel_events":400,"wheel_delta_px":60.0,"farthest_px":12000.0,"event_to_frame_built_ms":{"p50":14.983,"p95":16.736,"max":17.357},"vsync_to_build_ms":{"p50":0.079,"p95":0.582,"max":0.613},"build_ms":{"p50":0.121,"p95":0.655,"max":1.811},"raster_ms":{"p50":0.647,"p95":0.84,"max":1.97},"after_frame_ms":{"p50":0.035,"p95":0.051,"max":0.089},"frames":917},"table_marked":{"things":500,"wheel_events":400,"wheel_delta_px":60.0,"farthest_px":12000.0,"event_to_frame_built_ms":{"p50":14.982,"p95":16.696,"max":23.009},"vsync_to_build_ms":{"p50":0.077,"p95":0.58,"max":0.76},"build_ms":{"p50":0.13,"p95":0.749,"max":3.048},"raster_ms":{"p50":0.847,"p95":0.971,"max":1.796},"after_frame_ms":{"p50":0.031,"p95":0.053,"max":0.331},"frames":924},"below_seen":{"things":500,"wheel_events":400,"wheel_delta_px":60.0,"farthest_px":12000.0,"event_to_frame_built_ms":{"p50":14.822,"p95":16.857,"max":26.439},"vsync_to_build_ms":{"p50":0.566,"p95":0.593,"max":2.423},"build_ms":{"p50":0.094,"p95":1.946,"max":4.116},"raster_ms":{"p50":0.358,"p95":0.551,"max":3.423},"after_frame_ms":{"p50":0.017,"p95":0.031,"max":0.422},"frames":921},"below_waiting":{"things":500,"wheel_events":400,"wheel_delta_px":60.0,"farthest_px":12000.0,"event_to_frame_built_ms":{"p50":14.885,"p95":17.237,"max":24.987},"vsync_to_build_ms":{"p50":0.563,"p95":0.594,"max":3.935},"build_ms":{"p50":0.102,"p95":1.648,"max":4.047},"raster_ms":{"p50":0.384,"p95":0.558,"max":1.766},"after_frame_ms":{"p50":0.394,"p95":0.606,"max":1.462},"frames":917}},"former_marks":{"page_plain":{"things":500,"wheel_events":400,"wheel_delta_px":60.0,"farthest_px":12000.0,"event_to_frame_built_ms":{"p50":14.777,"p95":16.262,"max":26.749},"vsync_to_build_ms":{"p50":0.088,"p95":0.586,"max":12.608},"build_ms":{"p50":0.448,"p95":0.726,"max":9.646},"raster_ms":{"p50":0.666,"p95":0.865,"max":5.609},"frames":923},"page_marked":{"things":500,"wheel_events":400,"wheel_delta_px":60.0,"farthest_px":12000.0,"event_to_frame_built_ms":{"p50":14.546,"p95":16.335,"max":22.158},"vsync_to_build_ms":{"p50":0.083,"p95":0.584,"max":2.483},"build_ms":{"p50":0.527,"p95":1.082,"max":10.71},"raster_ms":{"p50":0.888,"p95":1.039,"max":2.625},"frames":917},"table_plain":{"things":500,"wheel_events":400,"wheel_delta_px":60.0,"farthest_px":12000.0,"event_to_frame_built_ms":{"p50":14.617,"p95":16.533,"max":21.492},"vsync_to_build_ms":{"p50":0.081,"p95":0.584,"max":6.545},"build_ms":{"p50":0.132,"p95":1.272,"max":6.417},"raster_ms":{"p50":0.941,"p95":1.168,"max":2.197},"frames":916},"table_marked":{"things":500,"wheel_events":400,"wheel_delta_px":60.0,"farthest_px":12000.0,"event_to_frame_built_ms":{"p50":14.544,"p95":16.924,"max":20.053},"vsync_to_build_ms":{"p50":0.086,"p95":0.585,"max":7.484},"build_ms":{"p50":0.153,"p95":1.396,"max":6.231},"raster_ms":{"p50":1.05,"p95":1.409,"max":6.597},"frames":920}}}
```
