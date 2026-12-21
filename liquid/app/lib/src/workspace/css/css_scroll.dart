import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/scheduler.dart';
import 'package:flutter/widgets.dart';

import 'css_box.dart';
import 'css_scene.dart';

const _glide = Duration(milliseconds: 300);
const _held = 0.6;
const _fade = 0.25;

final class CssScroll {
  CssScroll(this.scene, {required this.moved});

  final Scene scene;
  final void Function() moved;
  final _gliding = <Object, Ticker>{};
  final _bars = <Object, Ticker>{};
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
          box.style.scrollsX && room(box.scroll.dx, by.dx, range.width);
      if (down && by.dy.abs() >= by.dx.abs() || across) return box;
    }
    return null;
  }

  void by(Box box, Offset by) {
    _gliding.remove(box.token)?.dispose();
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

  void to(Box box, double? left, double? top, {required bool smooth}) {
    final token = box.token;
    _gliding.remove(token)?.dispose();
    final from = box.scroll;
    final style = box.style;
    final to = _within(
      box,
      Offset(
        style.clipsX ? left ?? from.dx : from.dx,
        style.clipsY ? top ?? from.dy : from.dy,
      ),
    );
    if (!smooth || scene.still || to == from) return _move(box, to);
    final ticker = _gliding[token] = Ticker((elapsed) {
      final share = (elapsed.inMicroseconds / _glide.inMicroseconds).clamp(
        0.0,
        1.0,
      );
      final now = boxes[token];
      if (now == null || share == 1) _gliding.remove(token)?.dispose();
      if (now == null) return;
      _move(now, Offset.lerp(from, to, Curves.easeInOut.transform(share))!);
    });
    unawaited(ticker.start());
  }

  Offset _within(Box box, Offset at) {
    final range = box.scrollRange;
    return Offset(at.dx.clamp(0, range.width), at.dy.clamp(0, range.height));
  }

  void _move(Box box, Offset at) {
    final to = _within(box, at);
    if (to == box.scroll) return;
    box.scroll = to;
    box.owner.record = null;
    for (final layer in scene.root!.all.where((inner) => inner.within(box))) {
      layer.owner.record = null;
    }
    scene.painted();
    moved();
  }

  void reveal(Box box, String block, String inline, {required bool smooth}) {
    for (var up = box.anchor; up != null; up = up.anchor) {
      if (!up.clips) continue;
      final at = (box.global - up.global - up.border.topLeft) & box.size;
      final room = up.inner.size;
      to(
        up,
        up.scroll.dx + _shift(inline, at.left, at.right, room.width),
        up.scroll.dy + _shift(block, at.top, at.bottom, room.height),
        smooth: smooth,
      );
    }
  }

  void revealPage(Rect place, String block, {required bool smooth}) {
    final page = this.page;
    if (page == null || !page.hasPixels) return;
    final by = _shift(
      block,
      place.top / scene.scale,
      place.bottom / scene.scale,
      page.viewportDimension,
    );
    final to = (page.pixels + by).clamp(
      page.minScrollExtent,
      page.maxScrollExtent,
    );
    if (!smooth || scene.still) return page.jumpTo(to);
    unawaited(page.animateTo(to, duration: _glide, curve: Curves.easeInOut));
  }

  static double _shift(String where, double from, double to, double room) =>
      switch (where) {
        'start' => from,
        'end' => to - room,
        'center' => (from + to - room) / 2,
        _ when from < 0 => from,
        _ when to > room => to - room,
        _ => 0,
      };

  void dispose() {
    for (final ticker in [..._gliding.values, ..._bars.values]) {
      ticker.dispose();
    }
    _gliding.clear();
    _bars.clear();
  }
}
