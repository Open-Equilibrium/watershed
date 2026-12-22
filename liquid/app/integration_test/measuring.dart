import 'dart:convert';
import 'dart:ffi';
import 'dart:io';
import 'dart:ui' show FrameTiming;

const _userInitiated = 0x00FFFFFF;
const _latencyCritical = 0xFF00000000;
const _heldBack = Duration(milliseconds: 50);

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
