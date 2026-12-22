import 'dart:math' as math;
import 'dart:ui';

import 'package:flutter/foundation.dart' show listEquals;

import 'css_beside.dart';
import 'css_box.dart';
import 'css_inline.dart';
import 'css_kinds.dart';
import 'css_layout_native.dart';
import 'css_lines.dart';
import 'css_shape.dart';
import 'css_style.dart';
import 'css_value.dart';
import 'css_wrap.dart';

typedef HostAt = InlineHost Function(double width);

final class TextFlow {
  TextFlow(this.box, this.shaper, this.hostAt, this.basis);

  final Box box;
  final TextShaper shaper;
  final HostAt hostAt;
  final double basis;
  late final _units = unitsOf(box.pieces!, shaper, _base);
  final _placed = <double, InlineLines>{};
  List<Band>? around;
  (double, List<Band>, InlineLines)? _around;

  late final _floats = [
    for (final piece in box.pieces!)
      if (piece.kind == PieceKind.float) piece.host,
  ];

  CssStyle get _base => box.parent!.style;

  late final double widest = _floats.fold(
    _wide(double.infinity),
    (sum, box) => sum + hostAt(maxContent).atomic(box).size.width,
  );

  late final double narrowest = _floats.fold(
    _wide(0, least: true),
    (most, box) => math.max(most, hostAt(minContent).atomic(box).size.width),
  );

  double _wide(double room, {bool least = false}) {
    final host = hostAt(least ? minContent : maxContent);
    final indent = resolve(_base.map['text-indent'], 0);
    return LineBreaker.widest(
      _breaker(host).lines(room, least: least, indent: indent),
    );
  }

  List<Line> _broken(InlineHost host, double width, double indent) {
    final breaker = _breaker(host);
    final usual = breaker.lines(width, indent: indent);
    final count = usual.length;
    if (_base.nowrap || count < 2) return usual;
    final wrapping = Wrapping(breaker, _base, width);
    switch (_base.str('text-wrap-style')) {
      case 'pretty':
        return wrapping.pretty(usual, indent: indent);
      case 'balance':
        final lines = wrapping.balanced(usual, indent);
        if (lines != null) return lines;
      default:
        return usual;
    }
    if (count > Wrapping.balancedLines) return usual;
    List<Line> at(double room) => _breaker(host).lines(room, indent: indent);
    final whole = usual.fold(0.0, (sum, line) => sum + line.width);
    bool torn(Line line) => line.units.any((unit) => unit.torn);
    var (least, most, best) = (whole / count * 0.8, width, usual);
    while (least + _base.zoom < most) {
      final middle = (least + most) / 2;
      final tried = at(middle);
      if (tried.length > count ||
          tried.any(torn) ||
          LineBreaker.widest(tried) > middle + 0.01) {
        least = middle;
      } else {
        (most, best) = (middle, tried);
      }
    }
    return best;
  }

  LineBreaker _breaker(InlineHost host) => LineBreaker(
    box.pieces!,
    shaper,
    (index) {
      final piece = box.pieces![index];
      if (piece.atomic) return host.atomic(piece.host).size.width;
      if (!piece.edge) return 0;
      final (:margin, :border, :padding) = host.sides(piece.host);
      final all = margin + border + padding;
      final starts = piece.kind == PieceKind.open;
      return starts != piece.style.rtl ? all.left : all.right;
    },
    _units,
    _base,
  );

  InlineLines at(double width) {
    final bands = around ?? const <Band>[];
    if (_floats.isNotEmpty || bands.isNotEmpty) {
      if (_around case (final wide, final held, final lines)
          when wide == width && listEquals(held, bands)) {
        return lines;
      }
      final lines = _beside(width, bands);
      _around = (width, bands, lines);
      return lines;
    }
    if (_placed.length > 4) _placed.clear();
    return _placed[width] ??= _place(width);
  }

  bool get _cuts => _base.clipsX && _base.str('text-overflow') == 'ellipsis';

  InlineLines _place(double width) {
    final host = hostAt(width);
    final base = _base;
    final clamp = base.map['line-clamp'];
    final indent = resolve(base.map['text-indent'], width);
    return LinePlacer(base, box.pieces!, shaper, host, width).place(
      _broken(host, width, indent),
      align: base.str('text-align', 'start'),
      last: base.str('text-align-last', 'auto'),
      indent: indent,
      most: clamp is num ? clamp.round() : null,
      cut: _cuts,
      halves: box.parent?.tag == fileTag,
    );
  }

  InlineLines _beside(double width, List<Band> bands) {
    final heights = <double>[];
    for (var turn = 0; ; turn++) {
      final lines = _Wrapped(this, width, bands, heights).lines(turn > 8);
      if (lines != null) return lines;
    }
  }
}

final class _Wrapped {
  _Wrapped(this.flow, this.width, List<Band> bands, this.heights)
    : beside = Beside(width, bands),
      host = flow.hostAt(width);

  final TextFlow flow;
  final double width;
  final List<double> heights;
  final InlineHost host;
  late final indent = resolve(flow._base.map['text-indent'], width);
  Beside beside;
  final placed = <AtomicPart>[];
  final waiting = <int>[];
  final undo = <(int, Beside)>[];

  bool _done(int piece) => placed.any((part) => part.piece == piece);

  void _place(int piece, double top) {
    final box = flow.box.pieces![piece].host;
    final (:size, rise: _, :margin) = host.atomic(box);
    final clear = box.style.str('clear', 'none');
    final x = beside.place(
      size,
      top,
      right: box.style.str('float') == 'right',
      clear: clear == 'none' ? null : clear,
    );
    placed.add(
      AtomicPart(piece)
        ..rect = margin.deflateRect(Offset(x, beside.last) & size),
    );
  }

  double _room(double top, double tall) {
    final (left, right) = beside.room(top, tall);
    return right - left;
  }

  (int, Line) _next(LineBreaker breaker, int start, double top, double tall) {
    final before = start == 0 ? indent : 0.0;
    var most = 1 << 30;
    while (true) {
      waiting.clear();
      undo.clear();
      final (end, line) = breaker.next(start, _room(top, tall), before, (
        piece,
        at,
        x, {
        required filled,
      }) {
        final room = _room(top, tall);
        if (_done(piece)) return room;
        final wide = host.atomic(flow.box.pieces![piece].host).size.width;
        final fits = !filled || waiting.isEmpty && wide <= room - x + 0.01;
        if (at >= most || !fits) {
          waiting.add(piece);
          return room;
        }
        undo.add((at, Beside.of(beside)));
        _place(piece, top);
        return _room(top, tall);
      });
      final late = undo.indexWhere((held) => held.$1 >= end);
      if (late < 0) {
        waiting.removeWhere((piece) => !_within(line, piece));
        return (end, line);
      }
      most = undo[late].$1;
      beside = undo[late].$2;
      placed.removeRange(placed.length - undo.length + late, placed.length);
    }
  }

  bool _within(Line line, int piece) =>
      line.units.any((unit) => unit.piece == piece);

  Iterable<Line>? _eased(LineBreaker breaker, int start, double top) {
    final base = flow._base;
    final pretty = base.str('text-wrap-style') == 'pretty';
    if (!pretty || base.nowrap || !beside.plain(top)) return null;
    final narrow = beside.narrow(top, double.maxFinite);
    for (final unit in breaker.after(start)) {
      final piece = flow.box.pieces![unit.piece];
      final aligned = piece.style.map['vertical-align'] ?? 'baseline';
      final lifted = piece.kind == PieceKind.open && aligned != 'baseline';
      if (narrow && (piece.atomic || lifted)) return null;
      if (piece.kind == PieceKind.float && !_done(unit.piece)) return null;
    }
    final tall = flow.shaper.lineHeight(base);
    double room(int line) => narrow ? _room(top + line * tall, tall) : width;
    final before = start == 0 ? indent : 0.0;
    final usual = breaker.lines(
      width,
      from: start,
      indent: before,
      rooms: room,
    );
    return Wrapping(
      breaker,
      base,
      width,
      room,
    ).pretty(usual, from: start, indent: before);
  }

  InlineLines? lines(bool settled) {
    final base = flow._base;
    final breaker = flow._breaker(host);
    final placer = LinePlacer(base, flow.box.pieces!, flow.shaper, host, width);
    final align = base.str('text-align', 'start');
    final cut = flow._cuts;
    var (first, last, wide) = (-1.0, 0.0, 0.0);
    var start = 0;
    Iterator<Line>? eased;
    for (var index = 0; !breaker.ends(start); index++) {
      if (index == heights.length) {
        heights.add(flow.shaper.lineHeight(base));
      }
      final tall = heights[index];
      var top = placer.bottom;
      final usual = eased == null ? _next(breaker, start, top, tall) : null;
      eased ??= _eased(breaker, start, top)?.iterator;
      var (end, line) = eased != null && eased.moveNext()
          ? (start + eased.current.units.length, eased.current)
          : usual!;
      while (line.width > _room(top, tall) + 0.01) {
        final next = beside.below(top);
        if (next == null || !beside.narrow(top, tall)) break;
        top = next;
        (end, line) = _next(breaker, start, top, tall);
      }
      final (left, right) = beside.room(top, tall);
      final (baseline, reach) = placer.add(
        line.at(left, right - left),
        top,
        align,
        last: base.str('text-align-last', 'auto'),
        indent: start == 0 ? indent : 0,
        cut: cut,
      );
      final actual = placer.bottom - top;
      if (!settled &&
          actual > tall + 0.01 &&
          beside.room(top, actual) != (left, right)) {
        heights[index] = actual;
        return null;
      }
      for (final piece in waiting) {
        _place(piece, placer.bottom);
      }
      if (first < 0) first = baseline;
      last = baseline;
      wide = math.max(wide, reach);
      start = end;
    }
    return placer.beside(placed, (
      first: first,
      last: last,
      wide: wide,
    ), beside.floats);
  }
}
