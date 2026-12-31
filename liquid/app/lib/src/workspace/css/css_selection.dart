import 'dart:async';

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'css_box.dart';
import 'css_input.dart';
import 'css_kinds.dart';
import 'css_lines.dart';
import 'css_svg_shape.dart';

final class CssSelection(final CssInput input) {
  final focus = FocusNode(skipTraversal: true);
  final _menu = ContextMenuController();
  final _starts = <Box, Map<int, int>>{};
  String _text = '';
  int _base = 0;
  int _end = 0;
  int? _pointer;
  Timer? _hold;
  bool _dragged = false;

  bool _allowed(Box host) =>
      host.visible &&
      !host.chain.any(
        (box) =>
            box.acts ||
            box.isPart ||
            box.tag == markerTag ||
            undrawn(box) ||
            box.style.str('user-select') == 'none',
      );

  void _read() {
    final text = StringBuffer();
    Box? fraction;
    void visit(Box box) {
      if (box.gone || box.acts || undrawn(box)) return;
      if (!box.isText) {
        box.children.forEach(visit);
        return;
      }
      if (box.lines == null) return;
      for (final (index, piece) in box.pieces!.indexed) {
        if (piece.holds) {
          visit(piece.host);
        } else if (piece.kind == .text &&
            piece.text.isNotEmpty &&
            _allowed(piece.host)) {
          if (!_starts.containsKey(box)) {
            final row = box.parent?.parent;
            if (text.isNotEmpty) {
              text.write(fraction != null && fraction == row ? '/' : '\n');
            }
            fraction = row?.tag == 'mfrac' ? row : null;
          }
          (_starts[box] ??= {})[index] = text.length;
          text.write(piece.text);
        }
      }
    }

    visit(input.scene.modal ?? input.scene.root!);
    _text = text.toString();
  }

  int? _at(Offset at, [Box? hit]) {
    var distance = double.infinity;
    var line = double.infinity;
    (Box, TextPart, int, double)? nearest;
    search:
    for (final MapEntry(key: box, value: starts) in _starts.entries) {
      if (box.lines == null) continue;
      final local = input.scene.toLocal(box, at);
      for (final part in box.lines!.parts.whereType<TextPart>()) {
        if (part.ellipsis) continue;
        final piece = box.drawn[part.piece];
        final start = starts[part.piece % box.pieces!.length];
        if (start == null || hit != null && !identical(hit, piece.host)) {
          continue;
        }
        final r = part.place;
        final dx = local.dx - local.dx.clamp(r.left, r.right);
        final dy = local.dy - local.dy.clamp(r.top, r.bottom);
        final away = dx * dx + dy * dy;
        final across = (part.stood == null ? dy : dx).abs();
        if (across > line ||
            across == line && away >= distance ||
            hit != null && away > 0) {
          continue;
        }
        line = across;
        distance = away;
        final x = part.stood == null ? local.dx - r.left : local.dy - r.top;
        nearest = (box, part, start, x);
        if (away == 0) break search;
      }
    }
    if (nearest == null) return null;
    final (box, part, start, x) = nearest;
    final shape = input.scene.measure.shaper.shape(
      part.text(box.drawn),
      box.drawn[part.piece].style,
      spread: part.spread,
      rtl: part.rtl,
    );
    final offset = shape.paragraph
        .getPositionForOffset(Offset(x - part.before + shape.lead, 0))
        .offset;
    return start + (part.from + offset).clamp(part.from, part.to);
  }

  void _select(int base, int end) {
    _base = base;
    _end = end;
    final range = TextSelection(baseOffset: base, extentOffset: end);
    for (final MapEntry(key: box, value: starts) in _starts.entries) {
      final previous = box.selection;
      box.selection = null;
      for (final MapEntry(key: index, value: start) in starts.entries) {
        final length = box.pieces![index].text.length;
        final a = (range.start - start).clamp(0, length);
        final b = (range.end - start).clamp(0, length);
        if (a < b) (box.selection ??= {})[index] = TextRange(start: a, end: b);
        if (previous?[index] != box.selection?[index]) {
          box.pieces![index].host.owner.record = null;
        }
      }
    }
    input.scene.painted();
  }

  void clear() {
    _hold?.cancel();
    _pointer = null;
    _menu.remove();
    if (_base != _end) _select(0, 0);
    _base = _end = 0;
    _text = '';
    _starts.clear();
  }

  void dispose() {
    _hold?.cancel();
    _menu.remove();
    focus.dispose();
  }

  void down(PointerDownEvent event, Box? hit) {
    final extend = HardwareKeyboard.instance.isShiftPressed && _text.isNotEmpty;
    if (!extend) clear();
    if (hit == null ||
        !_allowed(hit) ||
        hit.chain.any((box) => box.links || box.tag == 'label') ||
        [
          'onPointerDown',
          'onPointerMove',
          'onContextMenu',
        ].any((name) => input.events.hears(hit, name))) {
      return;
    }
    if (_text.isEmpty) _read();
    final offset = _at(event.localPosition, hit);
    if (offset == null) return clear();
    _pointer = event.pointer;
    _dragged = extend;
    if (event.kind == .touch) {
      _hold = Timer(kLongPressTimeout, () {
        focus.requestFocus();
        _word(offset);
        _dragged = true;
      });
    } else {
      focus.requestFocus();
      _select(extend ? _base : offset, offset);
    }
  }

  void _word(int offset) {
    final start = offset == 0 ? 0 : _text.lastIndexOf('\n', offset - 1) + 1;
    final next = _text.indexOf('\n', offset);
    final painter = TextPainter(
      text: TextSpan(text: _text.substring(start, next < 0 ? null : next)),
      textDirection: .ltr,
    )..layout();
    final word = painter.getWordBoundary(TextPosition(offset: offset - start));
    painter.dispose();
    _select(start + word.start, start + word.end);
  }

  bool move(PointerEvent event) {
    if (event.pointer != _pointer || event.kind == .touch && !_dragged) {
      return false;
    }
    final offset = _at(event.localPosition);
    if (offset != null && offset != _end) {
      _dragged = true;
      _select(_base, offset);
    }
    return _dragged;
  }

  bool up(PointerUpEvent event, {required bool twice}) {
    if (event.pointer != _pointer) return false;
    _pointer = null;
    _hold?.cancel();
    if (event.kind == .touch) {
      if (!_dragged) return false;
      _menu.show(
        context: focus.context!,
        contextMenuBuilder: (_) => AdaptiveTextSelectionToolbar.buttonItems(
          anchors: TextSelectionToolbarAnchors(primaryAnchor: event.position),
          buttonItems: [ContextMenuButtonItem(type: .copy, onPressed: _copy)],
        ),
      );
    } else if (twice && !_dragged) {
      _word(_end);
    }
    return _dragged;
  }

  void _copy() {
    _menu.remove();
    final range = TextSelection(baseOffset: _base, extentOffset: _end);
    if (!range.isCollapsed) {
      unawaited(
        Clipboard.setData(ClipboardData(text: range.textInside(_text))),
      );
    }
  }

  KeyEventResult key(FocusNode node, KeyEvent event) {
    if (!node.hasPrimaryFocus || _text.isEmpty || event is KeyUpEvent) {
      return .ignored;
    }
    final keys = HardwareKeyboard.instance;
    final command = keys.isControlPressed || keys.isMetaPressed;
    final letters = CharacterBoundary(_text);
    switch (event.logicalKey) {
      case LogicalKeyboardKey.keyC when command:
        _copy();
      case LogicalKeyboardKey.keyA when command:
        _select(0, _text.length);
      case LogicalKeyboardKey.escape:
        clear();
      case LogicalKeyboardKey.arrowLeft ||
          LogicalKeyboardKey.arrowRight ||
          LogicalKeyboardKey.home ||
          LogicalKeyboardKey.end:
        final next = switch (event.logicalKey) {
          LogicalKeyboardKey.home => 0,
          LogicalKeyboardKey.end => _text.length,
          LogicalKeyboardKey.arrowLeft =>
            letters.getLeadingTextBoundaryAt(_end - 1) ?? 0,
          _ => letters.getTrailingTextBoundaryAt(_end) ?? _text.length,
        };
        _select(keys.isShiftPressed ? _base : next, next);
      default:
        return .ignored;
    }
    return .handled;
  }
}
