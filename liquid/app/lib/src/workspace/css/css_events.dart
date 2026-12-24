import 'package:flutter/foundation.dart';
import 'package:flutter/painting.dart';
import 'package:flutter/scheduler.dart';

import '../app_view.dart';
import 'css_box.dart';
import 'css_kinds.dart';
import 'css_scene.dart';
import 'css_value.dart';

typedef Settled = void Function({required bool refused});

final class const CssStep(
  final String on,
  final Box? box, {
  final Offset? at,
  final Json value = const {},
});

final class CssEvents({
  required final Scene scene,
  required final AppView app,
  required final List<Object> Function() fresh,
  required final Box Function(Box box) now,
}) {
  final _waiting = <int, Settled>{};
  final answered = ValueNotifier(0);
  int version = 0;
  int life = 0;

  static const _always = {
    'onInput',
    'onEnter',
    'onStep',
    'onEscape',
    'onFiles',
  };

  static const _twins = {
    'onPointerDown': 'onMouseDown',
    'onPointerMove': 'onMouseMove',
    'onPointerUp': 'onMouseUp',
    'onPointerEnter': 'onMouseEnter',
    'onPointerLeave': 'onMouseLeave',
  };

  var _window = const <Object?>{};
  final _later = <(Object, String), (Box, Json Function()?)>{};

  bool airs(String name) => _window.contains(name);

  bool hears(Box? box, String on) =>
      airs(on) || (_path(CssStep(on, box))?.isNotEmpty ?? false);

  void later(Box box, String on, {Json Function()? value}) {
    if (value == null ? box.handler(on) == null : !hears(box, on)) return;
    if (_later.isEmpty) {
      SchedulerBinding.instance.scheduleFrameCallback((_) {
        final due = {..._later};
        _later.clear();
        for (final MapEntry(key: (_, on), value: (box, value)) in due.entries) {
          send([CssStep(on, box, value: value?.call() ?? const {})]);
        }
      });
    }
    _later[(box.token, on)] = (box, value);
  }

  bool _matters(CssStep step, List<Object?> path) =>
      path.isNotEmpty ||
      airs(step.on) ||
      _always.contains(step.on) ||
      step.on == 'onBlur' && (step.box?.acts ?? false) ||
      step.on == 'onClick' &&
          (step.box?.chain.any(
                (up) => up.acts || up.links || up.tag == 'label',
              ) ??
              false);

  int send(List<CssStep> given, {Settled? then, bool reply = false}) {
    final steps = given.map(
      (step) => CssStep(
        step.on,
        step.box == null ? null : now(step.box!),
        at: step.at,
        value: step.value,
      ),
    );
    final heard = [
      for (final (index, step) in steps.indexed)
        if (_path(step) case final path? when _matters(step, path))
          {
            'on': step.on,
            'target': step.box?.host.id,
            'path': path,
            'value': step.value,
            if (index > 0) 'default': true,
          },
    ];
    if (heard.isEmpty) {
      then?.call(refused: false);
      return app.events;
    }
    final seq = ++app.events;
    final path = heard.first['path']! as List<List<Object?>>;
    final value = heard.first['value']! as Json;
    final [handler, ...at] = path.firstOrNull ?? const [0];
    if (then != null) _waiting[seq] = then;
    app.send(handler! as int, {
      if (path.isEmpty) 'op': 'event',
      if (at case [final x, final y, final width, final height]) ...{
        'x': x,
        'y': y,
        'width': width,
        'height': height,
      },
      ...value,
      'sent': {
        'on': heard.first['on'],
        'target': heard.first['target'],
        'version': version,
        'seq': seq,
        'path': path.skip(1).toList(),
        'then': heard.sublist(1),
        'boxes': fresh(),
        'reply': reply || then != null,
      },
    });
    return seq;
  }

  void heard(Json css) {
    if (css['window'] case final List<Object?> names) _window = {...names};
    final heard = css['heard'];
    if (heard is! int) return;
    if (heard > answered.value) answered.value = heard;
    final refused = (css['held'] as List?) ?? const [];
    for (final seq in _waiting.keys.where((seq) => seq <= heard).toList()) {
      _waiting.remove(seq)!(refused: refused.contains(seq));
    }
  }

  void release() {
    life++;
    answered.value = app.events;
    final waiting = _waiting.values.toList();
    _waiting.clear();
    for (final then in waiting) {
      then(refused: false);
    }
  }

  static const _still = {
    'onPointerEnter',
    'onPointerLeave',
    'onMouseEnter',
    'onMouseLeave',
    'onScroll',
  };

  List<List<Object?>>? _path(CssStep step) {
    final path = <List<Object?>>[];
    for (var up = step.box; up != null; up = up.parent) {
      if (up.inert) return null;
      if (up.handler(step.on) ?? up.handler(_twins[step.on] ?? '')
          case final handler?) {
        path.add([handler, if (step.at case final at?) ..._place(up, at)]);
      }
      if (_still.contains(step.on)) break;
    }
    return path;
  }

  List<double> _place(Box box, Offset at) {
    final local = scene.toLocal(box, at);
    return [
      local.dx,
      local.dy,
      box.size.width,
      box.size.height,
    ].map((side) => tidy(side / scene.scale)).toList();
  }
}

double tidy(double value) =>
    value.isFinite ? (value * 100).roundToDouble() / 100 : 0;
