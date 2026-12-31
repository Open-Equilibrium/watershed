import 'dart:async';
import 'dart:ui';

import 'package:flutter/scheduler.dart';

import '../app_address.dart';
import '../app_view.dart';
import 'css_bitmap.dart';
import 'css_box.dart';
import 'css_elements.dart';
import 'css_files.dart';
import 'css_geometry.dart';
import 'css_input.dart';
import 'css_limits.dart';
import 'css_scroll.dart';
import 'css_snap.dart';
import 'css_value.dart';

final _place = RegExp(r'^[\w./-]+\.tsx?:\d+:\d+: ');

const _taking = {'focus', 'blur', 'select', 'picker', 'report', 'choose'};

final class CssAsks({
  required final AppOpening opening,
  required final CssElements elements,
  required final CssInput input,
  required final CssScroll scrolls,
  required final CssFiles files,
  required final CanvasDraws draws,
}) {
  bool get told => _told == (opening.ran, opening.drew);
  (int, int) _told = (0, 0);

  void tell() => _told = (opening.ran, opening.drew);

  void draw(List<Object?> asked) {
    elements.scene.ink.renew();
    var (count, bytes) = (0, 0);
    for (final draw in asked.cast<List<Object?>>()) {
      final [turn as int, id as int, width, height, commands as List] = draw;
      if (turn <= opening.drew) continue;
      opening.drew = turn;
      final size = Size(number(width), number(height));
      final parts = draws.add(id, size, commands);
      count += parts.count;
      bytes += parts.bytes;
      if (count > maxDrawCommands || bytes > maxDrawBytes) {
        throw const AppRefused('Its canvases draw too much at once.');
      }
    }
    settled();
  }

  void settled() {
    final scene = elements.scene;
    final drawn = draws.flush(scene.ink);
    if (drawn.isEmpty) return;
    for (final id in drawn) {
      elements[id]?.owner.record = null;
    }
    scene.painted();
    final held = scene.root!.all.fold(
      draws.hiddenPixels,
      (sum, box) => sum + (box.bitmap?.pixels ?? 0),
    );
    if (held > maxImagesPixels) {
      throw const AppRefused('Its canvases have too many pixels together.');
    }
  }

  void run(List<Object?> asks) {
    for (final ask in asks.cast<List<Object?>>()) {
      final [turn as int, id, what as String, ...rest] = ask;
      if (turn <= opening.ran) continue;
      opening.ran = turn;
      _run(id, what, rest);
    }
  }

  void _run(Object? id, String what, List<Object?> rest) {
    if (what == 'failed') return _failed('${rest.firstOrNull}');
    final busy = AppLinks.asking || CssFiles.asking;
    if (busy && _taking.contains(what)) return;
    if ((what, rest) case ('choose', [final bool many, final String accept])) {
      return unawaited(files.choose(id, many: many, accept: accept));
    }
    final box = elements[id];
    if (box == null) return;
    switch ((what, rest)) {
      case ('scroll', [final num? left, final num? top, final bool? smooth]):
        final scale = elements.scene.scale;
        final (across, down) = (
          left == null ? null : left * scale,
          top == null ? null : top * scale,
        );
        if (input.texts[box.token] case final text?) {
          return text.slide(across, down);
        }
        scrolls.to(box, across, down, smooth: smooth);
      case (
        'reveal',
        [final String block, final String inline, final bool? smooth],
      ):
        scrolls.reveal(box, block, inline, smooth: smooth);
        if (input.used) _page(box, elements.place(box), block, smooth);
      case ('focus', _):
        input.focus(box);
      case ('select', [final int from, final int to]):
        input.texts[box.token]?.select(from, to);
      case ('picker', _):
        input.openers[box.token]?.call();
      case ('report', [final String message]):
        input.noted(box, message);
      case ('blur', _):
        input.blur(box);
      case ('capture', _):
        input.capture(box);
      case ('release', _):
        input.release(box);
    }
  }

  void land(Box box, [Rect? match]) {
    if (elements.scene.relayout) {
      return SchedulerBinding.instance.addPostFrameCallback((_) {
        if (input.focusOf(box).hasFocus) input.land(input.now(box));
      });
    }
    var (from, seen) = match == null ? elements.shape(box) : (box, match);
    for (Box? up = from; up != null; up = up.anchor) {
      if (keepsUp(up)) return;
      if (!up.clips || identical(up, from)) continue;
      var at = elements.within(up, from, seen);
      if (up.style.scrolls) {
        scrolls.show(up, box, at);
        at = elements.within(up, from, seen);
      }
      seen = at.overlaps(up.inner) ? at.intersect(up.inner) : at;
      from = up;
    }
    _page(box, elements.global(from, seen), 'focus', false);
  }

  void _page(Box box, Rect place, String block, bool? smooth) {
    final page = elements.window ?? .zero;
    final at = place.shift(-page.topLeft);
    final area = pagedArea(box, at, elements.scene.root!, page.size);
    scrolls.revealPage(area, block, smooth: smooth);
  }

  void _failed(String message) => opening.app.refused(
    _place.hasMatch(message) ? 'This App had a problem. “$message”' : message,
  );
}
