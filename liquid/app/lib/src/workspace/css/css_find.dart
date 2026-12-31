import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../../agent/file_find.dart';
import '../../shortcuts/keymap.dart';
import '../../theme/tokens.g.dart';
import 'css_asks.dart';
import 'css_box.dart';
import 'css_kinds.dart';
import 'css_lines.dart';
import 'css_svg_shape.dart';

typedef _Words = ({Box box, List<int> starts, List<TextPart> parts});

final class CssFind(final CssAsks asks) {
  late final _find = FileFind()..addListener(_mark);
  late final _shortcut = Fixed.findInDocument.bind([_open]).keys.single;
  final _portal = OverlayPortalController();
  FocusNode? _back;
  final _words = <_Words>[];
  Box? _active;
  int _step = 0;
  var stale = false;

  bool _seen(Box box, TextPart part) {
    if (part.ellipsis) return false;
    final selection = asks.input.selection;
    final host = box.drawn[part.piece].host;
    return selection.legible(host) &&
        !host.chain.any(
          (up) => up.gone || undrawn(up) || up.style.opacity == 0,
        ) &&
        !selection
            .seenArea(box, reach: true, part: part.place)
            .deflate(0.5)
            .isEmpty;
  }

  void read() {
    final scene = asks.elements.scene;
    if (!stale || !_find.shown || scene.relayout) return;
    stale = false;
    _words.clear();
    final texts = <String>[];
    for (final box in (scene.modal ?? scene.root!).all) {
      final pieces = box.pieces;
      if (pieces == null) continue;
      final parts = [
        for (final part in box.lines?.parts ?? const <Part>[])
          if (part is TextPart && _seen(box, part)) part,
      ];
      if (parts.isEmpty) continue;
      final shown = <int, List<TextPart>>{};
      for (final part in parts) {
        (shown[part.piece % pieces.length] ??= []).add(part);
      }
      final (text, starts) = (StringBuffer(), <int>[]);
      for (final (index, piece) in pieces.indexed) {
        starts.add(text.length);
        var at = 0;
        void skip(int to) {
          final gap = piece.text.substring(at, math.max(at, to));
          text.write(gap.trim().isEmpty ? gap : '\n' * gap.length);
        }

        final held = shown[index]?..sort((a, b) => a.from - b.from);
        for (final part in held ?? const <TextPart>[]) {
          skip(part.from);
          text.write(piece.text.substring(part.from, part.to));
          at = part.to;
        }
        skip(piece.text.length);
      }
      _words.add((box: box, starts: starts, parts: parts));
      texts.add('$text');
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
    if (scene.relayout) return;
    final reveal = _step != _find.steps;
    _step = _find.steps;
    if (_find.match case final match?) {
      final (:box, :starts, :parts) = _words[match.text];
      final marks = (_active = box).selection = {};
      Rect? first;
      for (final (index, start) in starts.indexed) {
        final range = TextRange(
          start: math.max(0, match.range.start - start),
          end: math.min(
            box.pieces![index].text.length,
            match.range.end - start,
          ),
        );
        if (range.end <= range.start) continue;
        marks[index] = range;
        for (final part in parts) {
          if (part.piece % starts.length != index) continue;
          box.drawn[part.piece].host.owner.record = null;
          if (part.from <= range.start && range.start < part.to) {
            first ??= part.place;
          }
        }
      }
      scene.painted();
      if (reveal) asks.land(box, first ?? parts.first.place);
    }
  }

  void _open() {
    if (!_find.shown) {
      _back = primaryFocus;
      asks.input.selection.clear();
      _portal.show();
    }
    _find.open();
    stale = true;
    read();
  }

  void _close({bool restore = true}) {
    _find
      ..close()
      ..clear();
    _words.clear();
    _portal.hide();
    final back = _back?.context == null ? asks.input.selection.focus : _back!;
    if (restore) back.requestFocus();
    _back = null;
  }

  void dispose() => _find.dispose();

  Widget _bar(BuildContext _, OverlayChildLayoutInfo info) {
    final elements = asks.elements;
    final top = math.max(0.0, elements.window?.top ?? 0) / elements.scene.scale;
    final at = MatrixUtils.transformPoint(
      info.childPaintTransform,
      Offset(info.childSize.width, top),
    );
    return Positioned(
      top: (at.isFinite ? at.dy : 0) + WsMetrics.space3,
      right:
          (at.isFinite ? info.overlaySize.width - at.dx : 0) + WsMetrics.space3,
      child: Material(
        type: MaterialType.transparency,
        child: TextFieldTapRegion(
          onTapOutside: (_) => _close(restore: false),
          child: FileFindBar(find: _find, onClose: _close, hint: 'Find in App'),
        ),
      ),
    );
  }

  Widget around(Widget child) => Focus(
    canRequestFocus: false,
    skipTraversal: true,
    includeSemantics: false,
    onKeyEvent: (_, event) {
      if (!_shortcut.accepts(event, HardwareKeyboard.instance)) return .ignored;
      _open();
      return .handled;
    },
    child: Stack(
      fit: .passthrough,
      children: [
        child,
        Positioned.fill(
          child: OverlayPortal.overlayChildLayoutBuilder(
            controller: _portal,
            overlayChildBuilder: _bar,
            child: null,
          ),
        ),
      ],
    ),
  );
}
