import 'package:flutter/material.dart';

import '../../agent/file_find.dart';
import '../../shortcuts/keymap.dart';
import '../../theme/tokens.g.dart';
import 'css_asks.dart';
import 'css_box.dart';
import 'css_kinds.dart';
import 'css_lines.dart';
import 'css_svg_shape.dart';

final class CssFind(final CssAsks asks) {
  late final _find = FileFind()..addListener(_mark);
  final _portal = OverlayPortalController();
  FocusNode? _back;
  final _lines = <(Box, List<(TextPart, int)>)>[];
  Box? _active;
  int _step = 0;

  bool get shown => _find.shown;

  void read() {
    if (!_find.shown) return;
    final scene = asks.elements.scene;
    _lines.clear();
    final texts = <String>[];
    for (final box in (scene.modal ?? scene.root!).all) {
      if (box.lines == null || !box.isText) continue;
      final parts = <(TextPart, int)>[];
      final text = StringBuffer();
      for (final part in box.lines!.parts.whereType<TextPart>()) {
        if (part.ellipsis) continue;
        final piece = box.drawn[part.piece];
        final host = piece.host;
        bool hidden(Box up) {
          if (up.gone || undrawn(up) || up.style.opacity == 0) return true;
          if (up.kind == 'password') return true;
          if (!up.clips || up.style.scrolls) return false;
          return asks.elements
              .within(up, box, part.place)
              .intersect(up.inner)
              .isEmpty;
        }

        if (!host.visible || host.chain.any(hidden)) continue;
        parts.add((part, text.length - part.from));
        text.write(piece.text.substring(part.from, part.to));
      }
      if (text.isEmpty) continue;
      _lines.add((box, parts));
      texts.add(text.toString());
    }
    _find.read(texts);
  }

  void _mark() {
    final scene = asks.elements.scene;
    if (_active case final box?) {
      box.selection = null;
      for (final piece in box.drawn) {
        piece.host.owner.record = null;
      }
      _active = null;
      scene.painted();
    }
    final reveal = _step != _find.steps;
    _step = _find.steps;
    if (_find.match case final match?) {
      final (box, parts) = _lines[match.text];
      _active = box;
      Rect? first;
      for (final (part, offset) in parts) {
        final start = (match.range.start - offset).clamp(part.from, part.to);
        final end = (match.range.end - offset).clamp(part.from, part.to);
        if (end <= start) continue;
        first ??= part.place;
        final index = part.piece % box.pieces!.length;
        final marks = box.selection ??= {};
        marks[index] = TextRange(start: marks[index]?.start ?? start, end: end);
        box.drawn[part.piece].host.owner.record = null;
      }
      scene.painted();
      if (reveal && first != null) asks.land(box, first);
    }
  }

  void _open() {
    if (!_find.shown) {
      _back = primaryFocus;
      asks.input.selection.clear();
      _portal.show();
    }
    _find.open();
    read();
  }

  void _close({bool restore = true}) {
    _find
      ..close()
      ..clear();
    _lines.clear();
    _portal.hide();
    if (restore && _back?.context != null) _back!.requestFocus();
    _back = null;
  }

  void dispose() => _find.dispose();

  Widget around(Widget child) => CallbackShortcuts(
    bindings: Fixed.findInDocument.bind([_open]),
    child: OverlayPortal(
      controller: _portal,
      overlayChildBuilder: (_) => Positioned(
        top: WsMetrics.space3,
        right: WsMetrics.space3,
        child: Material(
          type: MaterialType.transparency,
          child: TextFieldTapRegion(
            onTapOutside: (_) => _close(restore: false),
            child: FileFindBar(
              find: _find,
              onClose: _close,
              hint: 'Find in App',
            ),
          ),
        ),
      ),
      child: child,
    ),
  );
}
