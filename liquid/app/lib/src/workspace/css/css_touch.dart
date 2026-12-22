import 'package:flutter/gestures.dart';
import 'package:flutter/widgets.dart';

import 'css_box.dart';
import 'css_input.dart';
import 'css_kinds.dart';

const _slop = 15.0;
const _steep = 1.25;
const _strays = 34.0;
const _across = {'left', 'right'};
const _along = {'up', 'down'};
const _all = {..._across, ..._along};
const _pans = {
  'auto': _all,
  'manipulation': _all,
  'pan-x': _across,
  'pan-y': _along,
  'pan-left': {'left'},
  'pan-right': {'right'},
  'pan-up': {'up'},
  'pan-down': {'down'},
};
const _untouched = {
  'inline',
  'table-row',
  'table-row-group',
  'table-header-group',
  'table-footer-group',
  'table-column',
  'table-column-group',
};

final class CssTouch {
  CssTouch(this.input);

  final CssInput input;
  var _speed = VelocityTracker.withKind(PointerDeviceKind.touch);
  int? _finger;
  Box? _hit;
  Offset _from = Offset.zero;
  Offset _at = Offset.zero;
  bool _far = false;
  bool _drives = false;
  bool _yields = false;
  Axis? _lock;
  Offset _strayed = Offset.zero;
  Set<String> _ways = _all;
  Box? _area;
  Drag? _page;

  bool get far => _far;

  bool pans(PointerEvent event) =>
      _drives && event.kind == PointerDeviceKind.touch;

  bool wins(int pointer) => _drives && !_yields && pointer == _finger;

  void down(PointerDownEvent event, Box? hit) {
    _finger = event.pointer;
    _hit = hit;
    _from = _at = event.position;
    _far = false;
    _speed = VelocityTracker.withKind(PointerDeviceKind.touch)
      ..addPosition(event.timeStamp, event.position);
    input.scrolls.halt();
  }

  static Set<String> waysOf(Box? hit) {
    var ways = _all;
    for (var box = hit; box != null; box = box.parent) {
      if (box.alone || !_untouched.contains(box.style.display)) {
        final given = box.style.str('touch-action', 'auto').split(' ');
        ways = ways.intersection({for (final word in given) ...?_pans[word]});
      }
      if (box.kind == 'range') ways = ways.intersection(_along);
      if (box.style.scrollsX || box.style.scrollsY) break;
    }
    return ways;
  }

  void moved(PointerEvent event) {
    if (event.pointer != _finger || _far) return;
    _speed.addPosition(event.timeStamp, event.position);
    final by = event.position - _from;
    if (by.distance <= _slop) return;
    _far = true;
    _ways = waysOf(_hit);
    final (wide, tall) = (by.dx.abs(), by.dy.abs());
    final way = wide > tall
        ? (by.dx > 0 ? 'left' : 'right')
        : (by.dy > 0 ? 'up' : 'down');
    if (!_ways.contains(way)) return;
    _drives = true;
    _strayed = Offset.zero;
    _lock = tall > wide * _steep
        ? Axis.vertical
        : wide > tall * _steep
        ? Axis.horizontal
        : null;
    _at = event.position;
    input.cancel(event);
    _latch(event, _within(by));
    _pan(by * (1 - _slop / by.distance));
  }

  void _latch(PointerEvent event, Offset by) {
    final hit = _hit;
    final text = input.texts[hit?.host.token];
    _yields = text?.scrolls(-by.dy) ?? false;
    if (_yields) return;
    _area = input.scrolls.scrollable(hit, -by);
    final page = input.scrolls.page;
    if (_area != null || by.dy == 0 || page == null) return;
    if (!page.physics.shouldAcceptUserOffset(page)) return;
    _page = page.drag(
      DragStartDetails(
        sourceTimeStamp: event.timeStamp,
        globalPosition: event.position,
        kind: event.kind,
      ),
      () => _page = null,
    );
  }

  Offset _within(Offset by) => Offset(
    _ways.any(_across.contains) ? by.dx : 0,
    _ways.any(_along.contains) ? by.dy : 0,
  );

  Offset _locked(Offset by) {
    final lock = _lock;
    if (lock == null) return by;
    _strayed += by;
    final (on, off) = lock == Axis.vertical
        ? (_strayed.dy, _strayed.dx)
        : (_strayed.dx, _strayed.dy);
    if (off.abs() > _strays) {
      _lock = null;
    } else if (on.abs() > _strays) {
      _strayed = Offset.zero;
    }
    return _on(lock, by);
  }

  static Offset _on(Axis? lock, Offset by) => switch (lock) {
    Axis.vertical => Offset(0, by.dy),
    Axis.horizontal => Offset(by.dx, 0),
    null => by,
  };

  void _pan(Offset given) {
    final by = _within(_locked(given));
    if (_area case final area?) {
      input.scrolls.by(input.now(area), -by * input.scene.scale);
    }
    _page?.update(
      DragUpdateDetails(
        globalPosition: _at,
        delta: Offset(0, by.dy),
        primaryDelta: by.dy,
      ),
    );
  }

  void pan(PointerEvent event) {
    if (event.pointer != _finger) return;
    _speed.addPosition(event.timeStamp, event.position);
    final by = event.position - _at;
    _at = event.position;
    _pan(by);
  }

  void end(PointerEvent event) {
    if (event.pointer != _finger) return;
    final speed = _speed.getVelocity().pixelsPerSecond;
    final by = _within(_on(_lock, speed));
    if (_area case final area?) {
      input.scrolls.fling(input.now(area), -by * input.scene.scale);
    }
    _page?.end(
      DragEndDetails(
        velocity: Velocity(pixelsPerSecond: Offset(0, by.dy)),
        primaryVelocity: by.dy,
      ),
    );
    stop();
  }

  void stop() {
    _page?.cancel();
    _page = null;
    if (_area case final area?) input.scrolls.rested(input.now(area));
    _area = null;
    _hit = null;
    _finger = null;
    _drives = false;
  }
}

class FingerRecognizer extends OneSequenceGestureRecognizer {
  FingerRecognizer(this.wins)
    : super(supportedDevices: const {PointerDeviceKind.touch});

  final bool Function(int pointer) wins;

  @override
  void handleEvent(PointerEvent event) {
    if (wins(event.pointer)) resolve(GestureDisposition.accepted);
    if (event is PointerUpEvent || event is PointerCancelEvent) {
      resolve(GestureDisposition.rejected);
      stopTrackingPointer(event.pointer);
    }
  }

  @override
  void didStopTrackingLastPointer(int pointer) {}

  @override
  String get debugDescription => 'finger';
}
