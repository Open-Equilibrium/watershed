import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/physics.dart';
import 'package:flutter/scheduler.dart';
import 'package:flutter/widgets.dart';

import 'css_box.dart';
import 'css_layers.dart';
import 'css_scene.dart';
import 'css_snap.dart';

const _glide = Duration(milliseconds: 300);
const _held = 0.6;
const _fade = 0.25;
const _pause = Duration(milliseconds: 100);
const _landing = Duration(milliseconds: 500);

final class CssScroll(
  final Scene scene, {
  required final void Function() moved,
  required final void Function(Box box) scrolled,
}) {
  this {
    scene.drifting = drifts;
  }

  final _gliding = <Object, Ticker>{};
  final _bars = <Object, Ticker>{};
  final _settling = <Object, Timer>{};
  final _loose = <Object>{};
  Map<Object, Box> boxes = const {};
  ScrollPosition? page;

  Box? scrollable(Box? hit, Offset by) {
    for (var box = hit; box != null; box = box.parent) {
      final range = box.scrollRange;
      bool room(double now, double by, double most) =>
          by < 0 ? now > 0.5 : by > 0 && now < most - 0.5;
      final down =
          box.style.scrollsY && room(box.scroll.dy, by.dy, range.height);
      final across =
          box.style.scrollsX &&
          room(box.scroll.dx - box.leftmost, by.dx, range.width);
      if (down && by.dy.abs() >= by.dx.abs() || across) return box;
      if (box.isLayer) return null;
    }
    return null;
  }

  void by(Box box, Offset by, {bool snap = true}) {
    _gliding.remove(box.token)?.dispose();
    _settling.remove(box.token)?.cancel();
    if (box.style.snaps != null) {
      snap ? _loose.add(box.token) : _loose.remove(box.token);
    }
    _shift(box, by);
  }

  bool drifts(Box box) =>
      _loose.contains(box.token) || _gliding.containsKey(box.token);

  void rested(Box box) {
    if (_loose.contains(box.token)) settle(box);
  }

  void settle(Box box) {
    final token = box.token;
    if (box.style.snaps == null) return;
    _settling.remove(token)?.cancel();
    _settling[token] = Timer(_pause, () {
      _settling.remove(token);
      if (boxes[token] case final now?) _land(now, now.scroll, thrown: false);
    });
  }

  bool _land(Box box, Offset end, {required bool thrown}) {
    _loose.remove(box.token);
    final snap = snapOf(box, box.scroll, end, thrown: thrown);
    if (snap == null) return false;
    scene.snapped[box.token] = snap;
    _glideTo(box, snap.at, thrown ? _landing : _glide, Curves.easeOutCubic);
    return true;
  }

  void _shift(Box box, Offset by) {
    final style = box.style;
    _move(
      box,
      box.scroll +
          Offset(style.scrollsX ? by.dx : 0, style.scrollsY ? by.dy : 0),
    );
    _show(box);
  }

  void _show(Box box) {
    final token = box.token;
    _bars.remove(token)?.dispose();
    box
      ..bar = 1
      ..owner.record = null;
    final ticker = _bars[token] = Ticker((elapsed) {
      final time = elapsed.inMicroseconds / 1e6;
      if (time < _held) return;
      final now = boxes[token];
      final left = scene.still ? 0.0 : 1 - (time - _held) / _fade;
      if (now == null || left <= 0) _bars.remove(token)?.dispose();
      if (now == null) return;
      now
        ..bar = math.max(0, left)
        ..owner.record = null;
      scene.painted();
    });
    unawaited(ticker.start());
  }

  void to(Box box, double? left, double? top, {bool? smooth}) {
    final token = box.token;
    _gliding.remove(token)?.dispose();
    final from = box.scroll;
    final style = box.style;
    var to = _within(
      box,
      Offset(
        style.clipsX ? left ?? from.dx : from.dx,
        style.clipsY ? top ?? from.dy : from.dy,
      ),
    );
    _loose.remove(token);
    if (snapOf(box, from, to) case final snap?) {
      scene.snapped[token] = snap;
      to = snap.at;
    }
    final glides = smooth ?? style.smooth;
    if (!glides) return _move(box, to);
    _glideTo(box, to, _glide, Curves.easeInOut);
  }

  void _glideTo(Box box, Offset to, Duration within, Curve curve) {
    final (token, from) = (box.token, box.scroll);
    _gliding.remove(token)?.dispose();
    if (scene.still || to == from) return _move(box, to);
    final ticker = _gliding[token] = Ticker((elapsed) {
      final share = (elapsed.inMicroseconds / within.inMicroseconds).clamp(
        0.0,
        1.0,
      );
      final now = boxes[token];
      if (now == null || share == 1) _gliding.remove(token)?.dispose();
      if (now == null) return;
      _move(now, Offset.lerp(from, to, curve.transform(share))!);
    });
    unawaited(ticker.start());
  }

  void fling(Box box, Offset speed) {
    final (x, y) = (
      FrictionSimulation(0.135, 0, speed.dx),
      FrictionSimulation(0.135, 0, speed.dy),
    );
    final thrown = speed.distance >= 50;
    final end = thrown ? Offset(x.finalX, y.finalX) : Offset.zero;
    if (_land(box, _within(box, box.scroll + end), thrown: thrown)) return;
    if (!thrown) return;
    final token = box.token;
    _gliding.remove(token)?.dispose();
    var before = Offset.zero;
    final ticker = _gliding[token] = Ticker((elapsed) {
      final time = elapsed.inMicroseconds / 1e6;
      final now = boxes[token];
      if (now == null || x.isDone(time) && y.isDone(time) || time > 3) {
        return _gliding.remove(token)?.dispose();
      }
      final at = Offset(x.x(time), y.x(time));
      _shift(now, at - before);
      before = at;
    });
    unawaited(ticker.start());
  }

  void halt() {
    for (final ticker in _gliding.values) {
      ticker.dispose();
    }
    _gliding.clear();
  }

  Offset _within(Box box, Offset at) {
    return box.bounded(at);
  }

  void _move(Box box, Offset at) {
    final to = _within(box, at);
    if (to == box.scroll) return;
    box.scroll = to;
    box.owner.record = null;
    for (final layer in scene.root!.all.where((inner) => inner.within(box))) {
      layer.owner.record = null;
    }
    scene
      ..painted()
      ..scrolled();
    moved();
    scrolled(box);
  }

  void reveal(Box box, String block, String inline, {bool? smooth}) {
    for (var up = box.anchor; up != null; up = up.anchor) {
      if (!up.clips) continue;
      final port = portOf(up);
      final at = areaOf(box, up).shift(-up.scroll - port.topLeft);
      final room = port.size;
      to(
        up,
        up.scroll.dx + _far(sided(inline, up), at.left, at.right, room.width),
        up.scroll.dy + _far(block, at.top, at.bottom, room.height),
        smooth: smooth,
      );
    }
  }

  void show(Box scroller, Box box, Rect seen) {
    final Rect(:topLeft, :size) = scroller.inner;
    final at = pagedArea(box, seen.shift(-topLeft), scroller, size);
    to(
      scroller,
      scroller.scroll.dx + _far('focus', at.left, at.right, size.width),
      scroller.scroll.dy + _far('focus', at.top, at.bottom, size.height),
      smooth: false,
    );
  }

  void revealPage(Rect place, String block, {bool? smooth}) {
    final page = this.page;
    if (page == null || !page.hasPixels) return;
    final by = _far(
      block,
      place.top / scene.scale,
      place.bottom / scene.scale,
      page.viewportDimension,
    );
    final to = (page.pixels + by).clamp(
      page.minScrollExtent,
      page.maxScrollExtent,
    );
    final glides = smooth ?? scene.root?.style.smooth ?? false;
    if (!glides || scene.still) return page.jumpTo(to);
    unawaited(page.animateTo(to, duration: _glide, curve: Curves.easeInOut));
  }

  static double _far(String where, double from, double to, double room) =>
      switch (where) {
        'start' => from,
        'end' => to - room,
        'center' => (from + to - room) / 2,
        'focus' when to <= 0 || from >= room => (from + to - room) / 2,
        'focus' when from <= 0 && to >= room => 0,
        'focus' when to - from > room => from > 0 ? from : to - room,
        _ when from < 0 => from,
        _ when to > room => to - room,
        _ => 0,
      };

  void dispose() {
    halt();
    for (final ticker in _bars.values) {
      ticker.dispose();
    }
    _bars.clear();
    for (final timer in _settling.values) {
      timer.cancel();
    }
    _settling.clear();
  }
}
