import 'dart:ui';

import '../app_address.dart';
import '../app_view.dart';
import 'css_elements.dart';
import 'css_input.dart';
import 'css_scroll.dart';

final _place = RegExp(r'^[\w./-]+\.tsx?:\d+:\d+: ');

const _taking = {'focus', 'blur', 'select', 'picker', 'report'};

final class CssAsks {
  CssAsks({
    required this.app,
    required this.elements,
    required this.input,
    required this.scrolls,
  });

  final AppView app;
  final CssElements elements;
  final CssInput input;
  final CssScroll scrolls;

  bool run(List<Object?> asks) {
    final before = app.ran;
    for (final ask in asks.cast<List<Object?>>()) {
      final [turn as int, id, what as String, ...rest] = ask;
      if (turn <= app.ran) continue;
      app.ran = turn;
      _run(id, what, rest);
    }
    return app.ran != before;
  }

  void _run(Object? id, String what, List<Object?> rest) {
    if (what == 'failed') return _failed('${rest.firstOrNull}');
    if (AppLinks.asking && _taking.contains(what)) return;
    final box = elements[id];
    if (box == null) return;
    switch ((what, rest)) {
      case ('scroll', [final num? left, final num? top, final bool smooth]):
        final scale = elements.scene.scale;
        scrolls.to(
          box,
          left == null ? null : left * scale,
          top == null ? null : top * scale,
          smooth: smooth,
        );
      case (
        'reveal',
        [final String block, final String inline, final bool smooth],
      ):
        scrolls.reveal(box, block, inline, smooth: smooth);
        if (input.used) {
          final page = elements.window?.topLeft ?? Offset.zero;
          final place = elements.place(box).shift(-page);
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
