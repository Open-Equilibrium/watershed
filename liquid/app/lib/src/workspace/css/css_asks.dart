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

final class CssAsks {
  CssAsks({
    required this.app,
    required this.elements,
    required this.input,
    required this.scrolls,
    required this.files,
  });

  final AppView app;
  final CssElements elements;
  final CssInput input;
  final CssScroll scrolls;
  final CssFiles files;

  bool get told => _told == app.ran;
  int _told = 0;

  void tell() => _told = app.ran;

  void draw(List<Object?> asks) {
    for (final ask in asks.cast<List<Object?>>()) {
      final [turn as int, id, what, ...rest] = ask;
      if (turn <= app.ran) continue;
      if (what != 'draw') return;
      app.ran = turn;
      _drawn(id, rest);
    }
  }

  void _drawn(Object? id, List<Object?> rest) {
    final [width, height, commands] = rest;
    final box = elements[id];
    if (box == null || box.tag != 'canvas') return;
    final scene = elements.scene;
    final bitmap = box.bitmap ??= CanvasBitmap();
    final size = Size(number(width), number(height));
    if (bitmap.draw(size, commands! as List<Object?>, scene.ink)) {
      box.owner.record = null;
      scene.painted();
    }
    final held = scene.root!.all.fold(
      0.0,
      (sum, box) => sum + (box.bitmap?.pixels ?? 0),
    );
    if (held > maxImagesPixels) {
      throw const AppRefused('Its canvases have too many pixels together.');
    }
  }

  void run(List<Object?> asks) {
    for (final ask in asks.cast<List<Object?>>()) {
      final [turn as int, id, what as String, ...rest] = ask;
      if (turn <= app.ran) continue;
      app.ran = turn;
      _run(id, what, rest);
    }
  }

  void _run(Object? id, String what, List<Object?> rest) {
    if (what == 'draw') return _drawn(id, rest);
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
          final page = elements.window ?? Rect.zero;
          final place = pagedArea(
            box,
            elements.place(box).shift(-page.topLeft),
            elements.scene.root!,
            page.size,
          );
          scrolls.revealPage(place, block, smooth: smooth);
        }
      case ('focus', _):
        input.focus(box, always: rest.firstOrNull == true);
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
