import 'dart:async';
import 'dart:ui';

import '../app_address.dart';
import '../app_view.dart';
import 'css_bitmap.dart';
import 'css_elements.dart';
import 'css_files.dart';
import 'css_input.dart';
import 'css_limits.dart';
import 'css_scroll.dart';
import 'css_snap.dart';
import 'css_value.dart';

final _place = RegExp(r'^[\w./-]+\.tsx?:\d+:\d+: ');

const _taking = {'focus', 'blur', 'select', 'picker', 'report', 'choose'};

final class CssAsks({
  required final AppView app,
  required final CssElements elements,
  required final CssInput input,
  required final CssScroll scrolls,
  required final CssFiles files,
  required final CanvasDraws draws,
}) {
  bool get told => _told == app.ran;
  int _told = 0;

  void tell() => _told = app.ran;

  void draw(List<Object?> asks) {
    elements.scene.ink.renew();
    for (final ask in asks.cast<List<Object?>>()) {
      final [turn as int, id, what, ...rest] = ask;
      if (turn <= app.ran) continue;
      if (what != 'draw') break;
      app.ran = turn;
      _draw(id! as int, rest);
    }
    settled();
  }

  void _draw(int id, List<Object?> rest) {
    final [width, height, commands] = rest;
    final size = Size(number(width), number(height));
    draws.add(id, size, commands! as List<Object?>);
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
    elements.scene.ink.renew();
    for (final ask in asks.cast<List<Object?>>()) {
      final [turn as int, id, what as String, ...rest] = ask;
      if (turn <= app.ran) continue;
      app.ran = turn;
      _run(id, what, rest);
    }
    settled();
  }

  void _run(Object? id, String what, List<Object?> rest) {
    if (what == 'draw') return _draw(id! as int, rest);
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
        scrolls.to(
          box,
          left == null ? null : left * scale,
          top == null ? null : top * scale,
          smooth: smooth,
        );
      case (
        'reveal',
        [final String block, final String inline, final bool? smooth],
      ):
        scrolls.reveal(box, block, inline, smooth: smooth);
        if (input.used) {
          final page = elements.window ?? .zero;
          final place = pagedArea(
            box,
            elements.place(box).shift(-page.topLeft),
            elements.scene.root!,
            page.size,
          );
          scrolls.revealPage(place, block, smooth: smooth);
        }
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

  void _failed(String message) => app.refused(
    _place.hasMatch(message) ? 'This App had a problem. “$message”' : message,
  );
}
