import 'dart:convert';
import 'dart:ffi';
import 'dart:io';

import 'package:flutter/gestures.dart';
import 'package:flutter/scheduler.dart';
import 'package:flutter/widgets.dart' hide Size;
import 'package:flutter_test/flutter_test.dart';

const _userInitiated = 0x00FFFFFF;
const _latencyCritical = 0xFF00000000;
const _heldBack = Duration(milliseconds: 50);
const _longFrame = 8.0;

double percentile(List<double> sorted, double share) =>
    sorted[((sorted.length - 1) * share).round()];

Map<String, double> spread(List<double> values) {
  final sorted = [...values]..sort();
  return {
    'p50': percentile(sorted, 0.5),
    'p95': percentile(sorted, 0.95),
    'max': sorted.last,
  };
}

void preventAppNap() {
  if (!Platform.isMacOS) return;
  final process = DynamicLibrary.process();
  final allocate = process
      .lookupFunction<
        Pointer<Uint8> Function(Size, Size),
        Pointer<Uint8> Function(int, int)
      >('calloc');
  final free = process
      .lookupFunction<
        Void Function(Pointer<Uint8>),
        void Function(Pointer<Uint8>)
      >('free');
  T named<T>(String name, T Function(Pointer<Uint8>) use) {
    final bytes = utf8.encode(name);
    final text = allocate(bytes.length + 1, 1);
    text.asTypedList(bytes.length).setAll(0, bytes);
    final result = use(text);
    free(text);
    return result;
  }

  final classOf = process
      .lookupFunction<
        Pointer<Void> Function(Pointer<Uint8>),
        Pointer<Void> Function(Pointer<Uint8>)
      >('objc_getClass');
  final selectorOf = process
      .lookupFunction<
        Pointer<Void> Function(Pointer<Uint8>),
        Pointer<Void> Function(Pointer<Uint8>)
      >('sel_registerName');
  final send = process
      .lookupFunction<
        Pointer<Void> Function(Pointer<Void>, Pointer<Void>),
        Pointer<Void> Function(Pointer<Void>, Pointer<Void>)
      >('objc_msgSend');
  final sendText = process
      .lookupFunction<
        Pointer<Void> Function(Pointer<Void>, Pointer<Void>, Pointer<Uint8>),
        Pointer<Void> Function(Pointer<Void>, Pointer<Void>, Pointer<Uint8>)
      >('objc_msgSend');
  final sendActivity = process
      .lookupFunction<
        Pointer<Void> Function(
          Pointer<Void>,
          Pointer<Void>,
          Uint64,
          Pointer<Void>,
        ),
        Pointer<Void> Function(Pointer<Void>, Pointer<Void>, int, Pointer<Void>)
      >('objc_msgSend');
  final activity = sendActivity(
    send(named('NSProcessInfo', classOf), named('processInfo', selectorOf)),
    named('beginActivityWithOptions:reason:', selectorOf),
    _userInitiated | _latencyCritical,
    named(
      'Measuring frames',
      (text) => sendText(
        named('NSString', classOf),
        named('stringWithUTF8String:', selectorOf),
        text,
      ),
    ),
  );
  send(activity, named('retain', selectorOf));
}

Map<String, double> frameStarts(List<FrameTiming> timings) {
  final waits = spread([
    for (final timing in timings) timing.vsyncOverhead.inMicroseconds / 1000,
  ]);
  if (waits['p95']! > _heldBack.inMilliseconds) {
    throw StateError(
      'The system held frames back before they were built ($waits ms), so '
      'this run measures the system and not the app.',
    );
  }
  return waits;
}

Map<String, Object> frameReport(List<FrameTiming> timings) {
  final build = [
    for (final timing in timings) timing.buildDuration.inMicroseconds / 1000,
  ];
  final raster = [
    for (final timing in timings) timing.rasterDuration.inMicroseconds / 1000,
  ];
  return {
    'vsync_to_build_ms': frameStarts(timings),
    'build_ms': spread(build),
    'raster_ms': spread(raster),
    'build_over_8_ms': build.where((time) => time > _longFrame).length,
    'raster_over_8_ms': raster.where((time) => time > _longFrame).length,
    'frames': timings.length,
  };
}

Future<Map<String, Object>> wheeled(
  WidgetTester tester,
  Finder list, {
  required int events,
  required double delta,
  VoidCallback? before,
  ValueChanged<double>? after,
  VoidCallback? done,
}) async {
  final scrollable = tester.state<ScrollableState>(list);
  final at = tester.getCenter(list);
  final timings = <FrameTiming>[];
  SchedulerBinding.instance.addTimingsCallback(timings.addAll);
  final toBuilt = <double>[];
  final from = scrollable.position.pixels;
  var farthest = 0.0;
  for (var index = 0; index < events; index++) {
    final wheel = index < events / 2 ? delta : -delta;
    before?.call();
    final watch = Stopwatch()..start();
    await tester.sendEventToBinding(
      PointerScrollEvent(
        position: at,
        scrollDelta: Offset(0, wheel),
        kind: .mouse,
      ),
    );
    await SchedulerBinding.instance.endOfFrame;
    toBuilt.add(watch.elapsedMicroseconds / 1000);
    final moved = (scrollable.position.pixels - from).abs();
    if (moved > farthest) farthest = moved;
    await Future<void>.delayed(const Duration(milliseconds: 16));
    after?.call(wheel);
  }
  done?.call();
  await Future<void>.delayed(const Duration(seconds: 2));
  SchedulerBinding.instance.removeTimingsCallback(timings.addAll);
  expect(farthest, greaterThan(events / 4 * delta.abs()));
  return {
    'wheel_events': events,
    'wheel_delta_px': delta.abs(),
    'farthest_px': farthest,
    'event_to_frame_built_ms': spread(toBuilt),
    ...frameReport(timings),
  };
}
