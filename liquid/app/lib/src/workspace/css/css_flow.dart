import 'dart:math' as math;
import 'dart:ui';

import 'package:flutter/foundation.dart' show listEquals;

import 'css_beside.dart';
import 'css_box.dart';
import 'css_inline.dart';
import 'css_kinds.dart';
import 'css_layout_native.dart';
import 'css_lines.dart';
import 'css_ruby.dart';
import 'css_shape.dart';
import 'css_style.dart';
import 'css_value.dart';
import 'css_wrap.dart';

typedef HostAt = InlineHost Function(double width);

final class TextFlow(
  final Box box,
  final TextShaper shaper,
  final HostAt hostAt,
  var double _basis,
) {
  late final _units = unitsOf(box.pieces!, shaper, _base);
  late final _count = box.pieces!.length;
  late final _leads = [
    for (final unit in unitsOf(box.leads, shaper, _leading!))
      unit.moved(_count),
  ];
  final _placed = <double, InlineLines>{};
  List<Band>? around;
  (double, List<Band>, InlineLines)? _around;

  late final _floats = [
    for (final piece in box.pieces!)
      if (piece.kind == .float) piece.host,
  ];

  late final bool _whole = isWhole(box.parent!, shaper);
  late final bool _holds = box.pieces!.any((piece) => piece.holds);

  double get basis => _basis;

  set basis(double basis) {
    if (basis == _basis) return;
    _basis = basis;
    around = null;
    bool stale(InlineLines lines) => _holds || lines.led;
    _placed.removeWhere((_, lines) => stale(lines));
    if (_around case (_, _, final lines) when stale(lines)) _around = null;
    if (_holds) _widest = _narrowest = null;
  }

  CssStyle get _base => box.parent!.style;

  CssStyle? get _leading => box.leads.isEmpty ? null : box.parent!.leading;

  LineBreaker? _opener(InlineHost host) =>
      box.leads.isEmpty ? null : _breaker(host, leading: true);

  int _past(LineBreaker plain, Unit last) =>
      plain.past(last, last.piece - _count);

  List<Line> _lines(
    LineBreaker breaker,
    InlineHost host,
    double room,
    double indent,
  ) {
    final opener = _opener(host);
    if (_whole) return breaker.lines(.infinity, indent: indent);
    if (opener == null || _leads.isEmpty) {
      return breaker.lines(room, indent: indent);
    }
    final (first, last) = opener.opening(room, indent);
    final from = _past(breaker, last);
    return [first, ...breaker.lines(room, from: from)];
  }

  double? _widest;
  double? _narrowest;

  double get widest => _widest ??= _floats.fold<double>(
    _wide(.infinity),
    (sum, box) => sum + hostAt(maxContent).atomic(box).size.width,
  );

  double get narrowest => _narrowest ??= _floats.fold<double>(
    _wide(0, least: true),
    (most, box) => math.max(most, hostAt(minContent).atomic(box).size.width),
  );

  double _wide(double room, {bool least = false}) {
    final host = hostAt(least ? minContent : maxContent);
    final indent = resolve(_base.map['text-indent'], 0);
    final breaker = _opener(host) ?? _breaker(host);
    if (_whole) (room, least) = (.infinity, false);
    if (least) return breaker.least(indent: indent);
    final lines = breaker.lines(room, indent: indent);
    return lines.fold(
      0,
      (most, line) => math.max(most, line.width + line.hung),
    );
  }

  static final _ordinary = RegExp(r'^[!-~]+(?: [!-~]+)*$');

  Line? _fitting(double width, double indent) {
    final piece = box.drawn.singleOrNull;
    if (piece == null ||
        piece.kind != .text ||
        !piece.fills ||
        piece.host != box.parent ||
        rubyAlign(box.parent!) != null ||
        _base.rtl ||
        _base.vertical ||
        _base.tracking < 0 ||
        resolve(_base.map['word-spacing'], _base.fontSize) < 0 ||
        _base.str('hyphens') == 'auto' ||
        _base.str('text-align-last') == 'justify' ||
        !_ordinary.hasMatch(piece.text)) {
      return null;
    }
    final shaped = shaper.shape(piece.text, _base);
    if (shaped.mixed) return null;
    final units = <Unit>[];
    var from = 0;
    var right = indent;
    for (final to in [...piece.joints, piece.text.length]) {
      if (to <= from) return null;
      final wide = shaped.between(from, to);
      right += shaper.raised(wide, _base);
      if (right > width) return null;
      units.add(Unit(0, from: from, to: to, width: wide));
      from = to;
    }
    return Line(units, right, forced: true);
  }

  List<Line> _broken(InlineHost host, double width, double indent) {
    if (_fitting(width, indent) case final line?) return [line];
    final breaker = _breaker(host);
    final usual = _lines(breaker, host, width, indent);
    final count = usual.length;
    if (_base.nowrap || count < 2 || _leading != null) return usual;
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
      if (middle <= least || middle >= most) break;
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

  LineBreaker _breaker(InlineHost host, {bool leading = false}) => LineBreaker(
    box.drawn,
    shaper,
    (index) {
      final piece = box.drawn[index];
      if (piece.atomic) return host.atomic(piece.host).size.width;
      if (!piece.edge || piece.kind == .float) return 0;
      final (:margin, :border, :padding) = host.sides(piece.host);
      final all = margin + border + padding;
      final starts = piece.kind == .open;
      return starts != piece.style.rtl ? all.left : all.right;
    },
    leading ? _leads : _units,
    leading ? _leading! : _base,
    laps: (index) {
      final ruby = host.atomic(box.drawn[index].host).ruby;
      return ruby == null ? (0, 0) : (ruby.before, ruby.after);
    },
  );

  InlineLines? _latest;
  double? _due;

  InlineLines? get latest => switch (_due) {
    null => _latest,
    final width => at(width),
  };

  double _before = 0;
  late final _rubies = box.pieces!.any((piece) => isRuby(piece.host));

  late final _plain =
      box.leads.isEmpty &&
      box.children.isEmpty &&
      box.pieces!.every(
        (piece) => const {
          PieceKind.text,
          PieceKind.open,
          PieceKind.close,
        }.contains(piece.kind),
      );

  bool get postpones => _plain && around == null;

  double postponed() => _due = narrowest;

  InlineLines at(double width) {
    _due = null;
    return _latest = _at(width);
  }

  InlineLines _at(double width) {
    if (_rubies) {
      final before = spareBefore(box, shaper);
      if (before != _before) {
        _before = before;
        _around = null;
        _placed.clear();
      }
    }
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
    return LinePlacer(
      base,
      box.drawn,
      shaper,
      host,
      width,
      leads: box.leads.length,
      before: _before,
    ).place(
      _broken(host, width, indent),
      align: rubyAlign(box.parent!) ?? base.str('text-align', 'start'),
      last: base.str('text-align-last', 'auto'),
      indent: indent,
      most: clamp is num ? clamp.round() : null,
      cut: _cuts,
      halves: box.parent?.tag == fileTag,
      leading: _leading,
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

final class _Wrapped(
  final TextFlow flow,
  final double width,
  List<Band> bands,
  final List<double> heights,
) {
  this : beside = Beside(width, bands), host = flow.hostAt(width);

  final InlineHost host;
  late final indent = resolve(flow._base.map['text-indent'], width);
  Beside beside;
  final placed = <AtomicPart>[];
  final waiting = <int>[];
  final undo = <(int, Beside)>[];

  bool _done(int piece) =>
      placed.any((part) => part.piece % flow._count == piece % flow._count);

  void _place(int piece, double top) {
    final box = flow.box.drawn[piece].host;
    final (:size, rise: _, :margin, ruby: _) = host.atomic(box);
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
      final wide = host.atomic(flow.box.drawn[piece].host).size.width;
      if (filled && (waiting.isNotEmpty || wide > room - x + 0.01)) {
        waiting.add(piece);
        return room;
      }
      undo.add((at, .of(beside)));
      _place(piece, top);
      return _room(top, tall);
    });
    final late = undo.indexWhere((held) => held.$1 >= end);
    if (late >= 0) {
      beside = undo[late].$2;
      placed.removeRange(placed.length - undo.length + late, placed.length);
    }
    waiting.removeWhere((piece) => !_within(line, piece));
    return (end, line);
  }

  bool _within(Line line, int piece) =>
      line.units.any((unit) => unit.piece == piece);

  Iterable<Line>? _eased(LineBreaker breaker, int start, double top) {
    final base = flow._base;
    final pretty = base.str('text-wrap-style') == 'pretty';
    if (!pretty || base.nowrap || !beside.plain(top)) return null;
    final narrow = beside.narrow(top, .maxFinite);
    for (final unit in breaker.after(start)) {
      final piece = flow.box.drawn[unit.piece];
      final aligned = piece.style.map['vertical-align'] ?? 'baseline';
      final lifted = piece.kind == .open && aligned != 'baseline';
      if (narrow && (piece.atomic || lifted)) return null;
      if (piece.kind == .float && !_done(unit.piece)) return null;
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
    var breaker = flow._breaker(host);
    final opener = flow._opener(host);
    final placer = LinePlacer(
      base,
      flow.box.drawn,
      flow.shaper,
      host,
      width,
      leads: flow.box.leads.length,
      before: flow._before,
    );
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
      final leads = start == 0 && opener != null;
      (int, Line) next(double top) {
        final found = _next(leads ? opener : breaker, start, top, tall);
        if (!leads) return found;
        final last = opener.unit(found.$1 - 1);
        return (flow._past(breaker, last), found.$2);
      }

      late int end;
      late Line line;
      while (true) {
        final usual = eased == null ? next(top) : null;
        if (opener == null) eased ??= _eased(breaker, start, top)?.iterator;
        (end, line) = eased != null && eased.moveNext()
            ? (start + eased.current.units.length, eased.current)
            : usual!;
        if (line.width <= _room(top, tall) + 0.01) break;
        final below = beside.below(top);
        if (below == null || !beside.narrow(top, tall)) break;
        top = below;
        if (eased == null) {
          breaker.uncut(start);
          opener?.uncut(start);
          continue;
        }
        final last = start == 0 ? null : breaker.unit(start - 1);
        breaker = flow._breaker(host);
        start = last == null ? 0 : breaker.past(last, last.piece);
        eased = null;
      }
      final (left, right) = beside.room(top, tall);
      final (baseline, reach) = placer.add(
        line.at(left, right - left),
        top,
        align,
        last: base.str('text-align-last', 'auto'),
        indent: start == 0 ? indent : 0,
        cut: cut,
        leading: leads ? flow._leading : null,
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
