import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter/scheduler.dart';
import 'package:flutter/widgets.dart';
import 'package:liquid/src/workspace/css/css_view.dart';

import 'app_lab_workspace.dart';

const _turns = 30;

Future<String> measure(
  CssViewState view,
  LabWorkspace workspace,
  Stopwatch opened,
  int seconds,
) async {
  await WidgetsBinding.instance.endOfFrame;
  final first = opened.elapsedMilliseconds;
  await Future<void>.delayed(const Duration(milliseconds: 1500));
  final timings = <FrameTiming>[];
  SchedulerBinding.instance.addTimingsCallback(timings.addAll);
  workspace.frames.clear();
  await Future<void>.delayed(Duration(seconds: seconds));
  SchedulerBinding.instance.removeTimingsCallback(timings.addAll);
  final canvases = <int, int>{};
  for (final canvas in workspace.frames) {
    canvases.update(canvas, (drawn) => drawn + 1, ifAbsent: () => 1);
  }
  final app = view.widget.app;
  final restyles = await _answers(
    workspace,
    (_) => app.opening.send(0, workspace.style),
  );
  final presses = _clickable(view) < 2
      ? const <double>[]
      : await _answers(workspace, (turn) {
          final boxes = view.scene.root!.all;
          final handlers = boxes.map((box) => box.handler('onClick')).nonNulls;
          app.opening.send(handlers.elementAt(turn.isEven ? 1 : 0), const {});
        }, drawn: true);
  double ms(Duration duration) => duration.inMicroseconds / 1000;
  return jsonEncode({
    'firstDrawMs': first,
    'nodes': view.scene.root!.all.length,
    'fps': (timings.length / seconds).round(),
    'build': _spread([for (final t in timings) ms(t.buildDuration)]),
    'raster': _spread([for (final t in timings) ms(t.rasterDuration)]),
    'canvasFps': [
      for (final drawn in canvases.values) (drawn / seconds).round(),
    ],
    'restyleRoundTrip': _spread(restyles),
    'pressToFrame': _spread(presses),
    'residentMiB': ProcessInfo.currentRss ~/ (1 << 20),
  });
}

int _clickable(CssViewState view) =>
    view.scene.root!.all.where((box) => box.handler('onClick') != null).length;

Future<List<double>> _answers(
  LabWorkspace workspace,
  void Function(int turn) ask, {
  bool drawn = false,
}) async {
  final times = <double>[];
  for (var turn = 0; turn < _turns; turn++) {
    workspace.heardAgain = Completer();
    final watch = Stopwatch()..start();
    ask(turn);
    await workspace.heardAgain.future.timeout(
      const Duration(seconds: 1),
      onTimeout: () {},
    );
    if (drawn) await WidgetsBinding.instance.endOfFrame;
    times.add(watch.elapsedMicroseconds / 1000);
    await Future<void>.delayed(const Duration(milliseconds: 20));
  }
  return times;
}

Map<String, Object> _spread(List<double> values) {
  if (values.isEmpty) return {'n': 0};
  final sorted = [...values]..sort();
  double round(double value) => (value * 100).round() / 100;
  double at(double share) => sorted[((sorted.length - 1) * share).round()];
  final slow = sorted.where((value) => value > 16.7).length;
  return {
    'n': sorted.length,
    'p50': round(at(0.5)),
    'p95': round(at(0.95)),
    'max': round(sorted.last),
    'over16.7': round(100 * slow / sorted.length),
  };
}
