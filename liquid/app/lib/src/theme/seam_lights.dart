import 'dart:async';
import 'dart:convert';
import 'dart:math' as math;

import 'package:flutter/foundation.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/scheduler.dart';

import 'tokens.g.dart';

typedef SeamChange = ({String id, int? at});

const _keptSeen = 100;
const _keptId = 16;
const _enoughInView = 24.0;

class SeamLights({
  required final Future<String?> Function() _read,
  required final Future<void> Function(String kept) _write,
}) {
  final _seen = <String, int>{};
  final _running = <String, SeamRun>{};
  final _waiting = <SeamPlace>{};
  var _seenUntil = 0;
  var _loaded = false;
  var _checking = false;

  Future<void> load() async {
    try {
      if (await _read() case final kept?) {
        if (jsonDecode(kept) case {
          'until': final int until,
          'seen': final Map<String, Object?> seen,
        }) {
          _seenUntil = until;
          seen.forEach((id, at) {
            if (at is int) _seen.putIfAbsent(id, () => at);
          });
        }
      }
    } on Object {
      _seenUntil = 0;
    }
    _loaded = true;
    if (_waiting.isNotEmpty) {
      _check();
      SchedulerBinding.instance.ensureVisualUpdate();
    }
  }

  static String _key(SeamChange change) =>
      change.id.length <= _keptId ? change.id : change.id.substring(0, _keptId);

  bool _isSeen(SeamChange change) =>
      _seen.containsKey(_key(change)) ||
      switch (change.at) {
        final at? => at <= _seenUntil,
        null => false,
      };

  void show(SeamPlace place) {
    if (_running[_key(place.change)] case final run?) return place.light(run);
    if (_loaded && _isSeen(place.change)) return;
    _waiting.add(place);
    _check();
  }

  void hide(SeamPlace place) => _waiting.remove(place);

  void _check() {
    if (_checking) return;
    _checking = true;
    SchedulerBinding.instance.addPostFrameCallback((_) {
      _checking = false;
      if (_loaded) _lightInView();
      if (_waiting.isNotEmpty) _check();
    });
  }

  void _lightInView() {
    _waiting.removeWhere((place) => _isSeen(place.change));
    final sights = Sights();
    final found = [
      for (final place in _waiting)
        if (sights.shows(place.box)) place,
    ];
    if (found.isEmpty) return;
    _waiting.removeAll(found);
    final run = SeamRun();
    final keys = {for (final place in found) _key(place.change)};
    for (final place in found) {
      _seen[_key(place.change)] =
          place.change.at ?? DateTime.now().millisecondsSinceEpoch;
      place.light(run);
    }
    _forgetOldest();
    if (run._start(() => keys.forEach(_running.remove))) {
      for (final key in keys) {
        _running[key] = run;
      }
    }
    unawaited(
      _write(jsonEncode({'until': _seenUntil, 'seen': _seen}))
          .then((_) {}, onError: (Object _) {}),
    );
  }

  void _forgetOldest() {
    if (_seen.length <= _keptSeen) return;
    final oldest = _seen.entries.toList()
      ..sort((a, b) => a.value.compareTo(b.value));
    for (final MapEntry(:key, :value) in oldest.take(
      _seen.length - _keptSeen,
    )) {
      _seen.remove(key);
      _seenUntil = math.max(_seenUntil, value);
    }
  }
}

abstract interface class SeamPlace() {
  SeamChange get change;
  RenderBox? get box;
  void light(SeamRun run);
}

class SeamRun() extends ChangeNotifier implements ValueListenable<double> {
  late final _ticker = Ticker(_tick);
  VoidCallback? _ended;
  var _value = 0.0;

  @override
  double get value => _value;

  bool get over => _value >= 1;

  bool _start(VoidCallback ended) {
    if (!hasListeners) return false;
    _ended = ended;
    _ticker.start();
    return true;
  }

  void _tick(Duration elapsed) {
    _value = math.min(
      1,
      elapsed.inMicroseconds / WsMetrics.motionSeam.inMicroseconds,
    );
    if (over) _end();
    notifyListeners();
  }

  void _end() {
    final ended = _ended;
    if (ended == null) return;
    _ended = null;
    _value = 1;
    _ticker.dispose();
    ended();
  }

  @override
  void removeListener(VoidCallback listener) {
    super.removeListener(listener);
    if (!hasListeners) _end();
  }
}

typedef _Sight = ({Matrix4 toView, Rect clip});

class Sights() {
  final _known = <RenderObject, _Sight?>{};

  _Sight? _of(RenderObject child) {
    if (_known.containsKey(child)) return _known[child];
    return _known[child] = _look(child);
  }

  _Sight? _look(RenderObject child) {
    final parent = child.parent;
    if (parent is RenderView) {
      return (toView: .identity(), clip: Offset.zero & parent.size);
    }
    if (parent == null || !parent.paintsChild(child)) return null;
    final over = _of(parent);
    if (over == null) return null;
    var clip = over.clip;
    if (parent.describeApproximatePaintClip(child) case final own?) {
      clip = clip.intersect(MatrixUtils.transformRect(over.toView, own));
      if (clip.isEmpty) return null;
    }
    final toView = over.toView.clone();
    parent.applyPaintTransform(child, toView);
    return (toView: toView, clip: clip);
  }

  bool shows(RenderBox? box, {double minimum = _enoughInView}) {
    if (box == null || !box.attached || !box.hasSize) return false;
    final sight = _of(box);
    if (sight == null) return false;
    final shown = MatrixUtils.transformRect(
      sight.toView,
      Offset.zero & box.size,
    ).intersect(sight.clip);
    return shown.width >= math.min(box.size.width, minimum) &&
        shown.height >= math.min(box.size.height, minimum);
  }
}
