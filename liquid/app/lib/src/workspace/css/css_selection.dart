import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/scheduler.dart';
import 'package:flutter/services.dart';

import '../../shortcuts/keymap.dart';
import 'css_box.dart';
import 'css_geometry.dart';
import 'css_input.dart';
import 'css_kinds.dart';
import 'css_lines.dart';
import 'css_svg_selection.dart';
import 'css_svg_shape.dart';
import 'css_svg_text.dart';

final class CssSelection(final CssInput input) {
  final focus = FocusNode(skipTraversal: true);
  final _menu = ContextMenuController();
  final _starts = <Box, Map<int, int>>{};
  late final _labels = <Box, ({Box svg, Map<int, SvgSpan> spans})>{};
  String _text = '';
  TextSelection _range = const .collapsed(offset: 0);
  Offset _from = .zero;
  double _slop = 0;
  int? _pointer;
  int? _device;
  Timer? _hold;
  bool _dragged = false;
  int? _frame;
  double _pageStart = 0;
  Offset _point = .zero;
  Duration? _last;
  Box? _origin;

  bool _allowed(Box host, {bool start = false}) {
    String? choice;
    for (final box in host.chain) {
      final own = box.style.str('user-select', 'auto');
      if (choice == null && own != 'auto') choice = own;
      if (choice == 'none' ||
          box.acts && box.tag != 'button' ||
          start && (box.links || box.tag == 'button' && choice != 'text') ||
          box.isPart ||
          box.tag == markerTag ||
          undrawn(box) ||
          box.style.opacity == 0) {
        return false;
      }
    }
    return true;
  }

  bool legible(Box host) =>
      host.visible &&
      host.style.fontSize >= 1 &&
      (host.style.inked.a > 0 || host.chain.any((up) => up.style.clipsText));

  Rect seenArea(Box box, {required bool reach, Rect? part}) {
    final root = input.scene.root!;
    var seen = placed(root, box, part ?? box.rect);
    for (var up = box.anchor; up != null; up = up.anchor) {
      if (!up.clips) continue;
      final port = placed(root, up, up.inner);
      final whole = reach && (up.style.scrollsX || up.style.scrollsY);
      seen = whole ? port : seen.intersect(port);
    }
    return seen.intersect(input.scene.whole);
  }

  void _read() {
    _starts.clear();
    _labels.clear();
    final text = StringBuffer();
    var gap = '';
    void add(Box box, int index, String words) {
      if (text.isNotEmpty) text.write(gap);
      gap = '';
      (_starts[box] ??= {})[index] = text.length;
      text.write(words);
    }

    void visit(Box box) {
      if (box.gone ||
          box.tag == 'img' ||
          box.acts && box.tag != 'button' ||
          undrawn(box)) {
        return;
      }
      final before = text.length;
      if (box.tag == 'svg') {
        for (final (label, span) in chartText(box, input.scene)) {
          if (!_allowed(span.owner) ||
              seenArea(
                box,
                reach: true,
                part: span.rect,
              ).deflate(0.5).isEmpty) {
            continue;
          }
          if (!_labels.containsKey(label) && text.length > before) gap = '\n';
          (_labels[label] ??= (svg: box, spans: {})).spans[span.index] = span;
          add(label, span.index, span.text);
        }
      } else if (!box.isText) {
        box.children.forEach(visit);
      } else if (!seenArea(box, reach: true).deflate(0.5).isEmpty) {
        for (final (index, piece) in box.pieces!.indexed) {
          if (piece.holds) {
            final length = text.length;
            visit(piece.host);
            if (text.length > length) gap = '';
          } else if (piece.kind == .text &&
              piece.text.isNotEmpty &&
              legible(piece.host) &&
              _allowed(piece.host)) {
            add(box, index, piece.text);
          }
        }
      }
      if (box.cell != null) {
        gap = text.length > before ? '\t' : '$gap\t';
      } else if (text.length > before) {
        gap = box.parent?.tag == 'mfrac' ? '/' : '\n';
      }
    }

    visit(input.scene.modal ?? input.scene.root!);
    _text = text.toString();
  }

  int? _at(Offset at, {bool on = false}) {
    final hit = input.scene.hit(at);
    final around = hit?.shape == true
        ? hit!.chain.firstWhere((box) => !box.shape)
        : hit != null && hit.flat
        ? hit.anchor!
        : hit;
    final near = around == null
        ? const <Box>[]
        : _starts.keys.where((box) => box.within(around)).toList();
    double away(double at, double from, double to) =>
        math.max(0, math.max(from - at, at - to));
    var least = (double.infinity, double.infinity);
    bool nearer(Rect rect, Offset at, {bool upright = true}) {
      final across = away(at.dy, rect.top, rect.bottom);
      final along = away(at.dx, rect.left, rect.right);
      final next = upright ? (across, along) : (along, across);
      if (next.$1 > least.$1 || next.$1 == least.$1 && next.$2 >= least.$2) {
        return false;
      }
      least = next;
      return true;
    }

    Box? box;
    int? chart;
    for (final other in near.isEmpty ? _starts.keys : near) {
      if (_labels[other] case final label?) {
        for (final span in label.spans.values) {
          final seen = seenArea(label.svg, reach: false, part: span.rect);
          if (!seen.isEmpty && nearer(seen, at)) {
            chart =
                _starts[other]![span.index]! +
                span.offset(input.scene.toLocal(label.svg, at));
            box = null;
          }
        }
      } else if (other.lines != null) {
        final seen = seenArea(other, reach: false);
        if (!seen.isEmpty && nearer(seen, at)) box = other;
      }
    }
    if (box == null) return on && least != (0.0, 0.0) ? null : chart;
    least = (double.infinity, double.infinity);
    final local = input.scene.toLocal(box, at);
    TextPart? part;
    for (final other in box.lines!.parts.whereType<TextPart>()) {
      if (!other.ellipsis &&
          _starts[box]!.containsKey(other.piece % box.pieces!.length) &&
          nearer(other.place, local, upright: other.stood == null)) {
        part = other;
      }
    }
    if (part == null || on && least != (0.0, 0.0)) return null;
    final shape = input.scene.measure.shaper.shape(
      part.text(box.drawn),
      box.drawn[part.piece].style,
      spread: part.spread,
      rtl: part.rtl,
    );
    final x = part.stood == null
        ? local.dx - part.place.left
        : local.dy - part.place.top;
    final offset = shape.paragraph
        .getPositionForOffset(Offset(x - part.before + shape.lead, 0))
        .offset;
    return _starts[box]![part.piece % box.pieces!.length]! +
        (part.from + offset).clamp(part.from, part.to);
  }

  void _select(int base, int end) {
    _range = TextSelection(baseOffset: base, extentOffset: end);
    for (final MapEntry(key: box, value: starts) in _starts.entries) {
      for (final MapEntry(key: index, value: start) in starts.entries) {
        final label = _labels[box];
        final span = label?.spans[index];
        final length = span?.text.length ?? box.pieces![index].text.length;
        final shift = span?.from ?? 0;
        final from = (_range.start - start).clamp(0, length);
        final to = (_range.end - start).clamp(0, length);
        final next = from < to
            ? TextRange(start: shift + from, end: shift + to)
            : null;
        if (next == box.selection?[index]) continue;
        final chosen = box.selection ??= {};
        next == null ? chosen.remove(index) : chosen[index] = next;
        (label?.svg ?? box.pieces![index].host).owner.record = null;
      }
    }
    input.scene.painted();
  }

  void _wipe() {
    if (_text.isEmpty) return;
    if (!_range.isCollapsed) _select(0, 0);
    _starts.clear();
    _labels.clear();
    _text = '';
  }

  void _cancelFrame() {
    if (_frame case final id?) {
      SchedulerBinding.instance.cancelFrameCallbackWithId(id);
    }
    _frame = null;
  }

  void removed(PointerRemovedEvent event) {
    if (event.device == _device) stop();
  }

  void stop() {
    _hold?.cancel();
    _pointer = null;
    _device = null;
    _origin = null;
    _cancelFrame();
    _last = null;
  }

  void clear() {
    stop();
    _dragged = false;
    _menu.remove();
    _wipe();
  }

  void renew() {
    if (_frame != null) stop();
    if (_origin case final box?) _origin = input.now(box);
    if (_text.isEmpty) return;
    if (!input.scene.relayout) return _renew();
    SchedulerBinding.instance.addPostFrameCallback((_) => _renew());
  }

  void _renew() {
    if (_text.isEmpty) return;
    if (input.scene.relayout) return clear();
    final (text, range) = (_text, _range);
    final chosen = range.textInside(text);
    _wipe();
    _read();
    for (final by in {0, _text.length - text.length}) {
      final start = range.start + by;
      if (start < 0 || start + chosen.length > _text.length) continue;
      if (!_text.startsWith(chosen, start)) continue;
      return _select(range.baseOffset + by, range.extentOffset + by);
    }
    clear();
  }

  void dispose() {
    _text = '';
    stop();
    _menu.remove();
    focus.dispose();
  }

  void down(PointerDownEvent event, Box? hit, {required bool focused}) {
    final further = focus.hasFocus && HardwareKeyboard.instance.isShiftPressed;
    if (!further) clear();
    if (hit == null ||
        !_allowed(hit, start: !further) ||
        event.kind == .touch &&
            hit.chain.any((box) => box.tag == 'label' || box.tag == 'button') ||
        const [
          'onPointerDown',
          'onPointerMove',
          'onContextMenu',
        ].any((name) => input.events.hears(hit, name))) {
      return;
    }
    _pointer = event.pointer;
    _device = event.device;
    if (event.kind == .touch) {
      _from = event.localPosition;
      _hold = Timer(kLongPressTimeout, () {
        _dragged = !input.touch.far && _word(_from);
      });
      return;
    }
    _origin = hit;
    _pageStart = input.scrolls.page?.pixels ?? 0;
    if (!focused) focus.requestFocus();
    if (further) return _reach(event.localPosition);
    _from = event.localPosition;
    _slop = input.events.hears(hit, 'onClick')
        ? kTouchSlop
        : kPrecisePointerPanSlop;
  }

  void _reach(Offset at) {
    if (_text.isEmpty) {
      _read();
      _range = .collapsed(offset: _at(_from) ?? 0);
    }
    _dragged = true;
    if (_at(at) case final end?) _select(_range.baseOffset, end);
  }

  bool _word(Offset at, {bool line = false}) {
    _wipe();
    _read();
    final offset = _at(at, on: true);
    if (offset == null) return false;
    final gap = RegExp(r'[\n\t]');
    final start = offset == 0 ? 0 : _text.lastIndexOf(gap, offset - 1) + 1;
    final next = _text.indexOf(gap, offset);
    if (line) {
      _select(start, next < 0 ? _text.length : next + 1);
      return true;
    }
    final painter = TextPainter(
      text: TextSpan(text: _text.substring(start, next < 0 ? null : next)),
      textDirection: .ltr,
    )..layout();
    final word = painter.getWordBoundary(TextPosition(offset: offset - start));
    painter.dispose();
    _select(start + word.start, start + word.end);
    return true;
  }

  void _extend([Duration? time]) {
    _frame = null;
    final scene = input.scene;
    final origin = _origin;
    if (origin == null || scene.relayout) return stop();
    final page = input.scrolls.page;
    final scale = scene.scale;
    final at = _point.translate(0, ((page?.pixels ?? 0) - _pageStart) * scale);
    final window = scene.root!.window!;
    final view = Rect.fromLTWH(0, window.from, scene.whole.width, window.view);
    final seconds = time == null || _last == null
        ? 0.0
        : ((time - _last!).inMicroseconds / 1e6).clamp(0.0, 0.05);
    _last = time ?? _last;
    double speed(double x, double low, double high) =>
        ((x - x.clamp(low, high)) * 20).clamp(-1200 * scale, 1200 * scale);
    void follow(Offset end) {
      _reach(end);
      _frame = SchedulerBinding.instance.scheduleFrameCallback(_extend);
    }

    for (final box in origin.chain) {
      final style = box.style;
      if (!style.scrollsX && !style.scrollsY) continue;
      final port = seenArea(box, reach: false, part: box.inner).intersect(view);
      if (port.deflate(0.5).isEmpty) continue;
      final velocity = Offset(
        style.scrollsX ? speed(at.dx, port.left, port.right) : 0,
        style.scrollsY ? speed(at.dy, port.top, port.bottom) : 0,
      );
      if (box.bounded(box.scroll + velocity) == box.scroll) continue;
      if (seconds > 0) {
        if (box.bounded(box.scroll + velocity * seconds) == box.scroll) {
          continue;
        }
        input.scrolls.by(box, velocity * seconds, snap: false);
      }
      return follow(
        Offset(
          at.dx.clamp(port.left, port.right - 0.01),
          at.dy.clamp(port.top, port.bottom - 0.01),
        ),
      );
    }
    if (page != null && scene.modal == null && page.hasContentDimensions) {
      final dy = speed(at.dy, view.top, view.bottom);
      final room = dy > 0
          ? math.min(
              scene.tall - view.bottom,
              (page.maxScrollExtent - page.pixels) * scale,
            )
          : math.min(view.top, (page.pixels - page.minScrollExtent) * scale);
      if (dy != 0 && room > 0.01) {
        final by = dy.sign * math.min(room, dy.abs() * seconds);
        if (by != 0) page.jumpTo(page.pixels + by / scale);
        return follow(
          Offset(at.dx, (dy > 0 ? view.bottom - 0.01 : view.top) + by),
        );
      }
    }
    _last = null;
    _reach(at);
  }

  bool move(PointerEvent event) {
    if (event.pointer != _pointer) return false;
    final far = (event.localPosition - _from).distance > _slop;
    if (event.kind == .touch) {
      if (_dragged) _reach(event.localPosition);
    } else if (_dragged || far) {
      _point = event.localPosition;
      _cancelFrame();
      _extend();
    }
    return _dragged;
  }

  bool up(PointerUpEvent event, {required int count}) {
    if (event.pointer != _pointer) return false;
    stop();
    if (event.kind == .touch) {
      if (!_dragged) return false;
      focus.requestFocus();
      offer(event.position);
    } else if (count > 1 && !_dragged) {
      _word(event.localPosition, line: count == 3);
    }
    return _dragged;
  }

  void offer(Offset at) {
    if (_range.isCollapsed) return;
    _menu.show(
      context: focus.context!,
      contextMenuBuilder: (_) => AdaptiveTextSelectionToolbar.buttonItems(
        anchors: TextSelectionToolbarAnchors(primaryAnchor: at),
        buttonItems: [ContextMenuButtonItem(type: .copy, onPressed: _copy)],
      ),
    );
  }

  void _copy() {
    _menu.remove();
    unawaited(Clipboard.setData(ClipboardData(text: _range.textInside(_text))));
  }

  KeyEventResult key(FocusNode _, KeyEvent event) {
    final keys = HardwareKeyboard.instance;
    final lead = keys.isLeadPressed && !keys.isOtherLeadPressed;
    final chosen = !_range.isCollapsed;
    final field = primaryFocus?.context
        ?.findAncestorStateOfType<EditableTextState>();
    if (field != null || event is KeyUpEvent) return .ignored;
    switch (event.logicalKey) {
      case .keyC when lead && chosen:
        _copy();
      case .keyA when lead:
        if (_text.isEmpty) _read();
        _select(0, _text.length);
      case .escape when chosen || _pointer != null:
        clear();
      case .arrowLeft || .arrowRight || .home || .end
          when chosen && keys.isShiftPressed:
        final letters = CharacterBoundary(_text);
        final (base, end) = (_range.baseOffset, _range.extentOffset);
        _select(base, switch (event.logicalKey) {
          .home => 0,
          .end => _text.length,
          .arrowLeft => letters.getLeadingTextBoundaryAt(end - 1) ?? 0,
          _ => letters.getTrailingTextBoundaryAt(end) ?? _text.length,
        });
      default:
        return .ignored;
    }
    return .handled;
  }
}
