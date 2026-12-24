import 'dart:math' as math;
import 'dart:ui';

import 'package:flutter/widgets.dart' show EdgeInsets, StringCharacters;

import 'css_beside.dart';
import 'css_box.dart';
import 'css_break.dart';
import 'css_inline.dart';
import 'css_justify.dart';
import 'css_ruby.dart';
import 'css_shape.dart';
import 'css_style.dart';
import 'css_turn.dart';
import 'css_value.dart';

typedef Row = ({int part, double top, double bottom});
typedef Edges = ({double first, double last, double wide});
typedef Atomic = ({Size size, double rise, EdgeInsets margin, Ruby? ruby});
typedef Sides = ({EdgeInsets margin, EdgeInsets border, EdgeInsets padding});

abstract interface class InlineHost() {
  Atomic atomic(Box box);

  Sides sides(Box box);
}

sealed class Part(final int piece) {
  Rect rect = .zero;
  Rect? stood;
  Offset _led = .zero;

  double get down => _led.dy;

  Rect get place => stood ?? rect;

  void lead(Offset by) {
    if (by == _led) return;
    final more = by - _led;
    _led = by;
    rect = rect.translate(more.dx, 0);
    lower(more.dy);
  }

  void lower(double by) => rect = rect.translate(0, by);
}

final class BoxPart(super.piece, {required final bool first}) extends Part {
  bool last = false;
  double baseline = 0;

  @override
  void lower(double by) {
    super.lower(by);
    baseline += by;
  }
}

final class AtomicPart(super.piece) extends Part {
  Ruby? ruby;
  double lift = 0;
  double baseline = 0;

  @override
  void lower(double by) {
    super.lower(by);
    baseline += by;
  }
}

final class SpotPart(
  super.piece, {
  required final bool fresh,
  required final bool back,
}) extends Part;

final class TextPart(super.piece, var int from, var int to) extends Part {
  bool rtl = false;
  double baseline = 0;
  double around = 0;
  double spread = 0;
  double before = 0;
  String sign = '';
  bool led = false;

  @override
  void lower(double by) {
    super.lower(by);
    baseline += by;
    around += by;
  }

  bool get ellipsis => piece < 0;

  String text(List<Piece> pieces) =>
      ellipsis ? '…' : '${pieces[piece].text.substring(from, to)}$sign';
}

final class InlineLines(
  final List<Part> parts,
  final double height,
  final double? first,
  final double? last,
  final double width,
  final List<Row> rows, [
  final List<Floated> floats = const [],
  final List<Part> gone = const [],
]) {
  Iterable<Part> get placed => parts.followedBy(gone);

  int get flowing => parts.length - floats.length;

  Iterable<Part> beside(int index) {
    var (low, high) = (0, rows.length);
    while (high - low > 1) {
      final middle = (low + high) >> 1;
      if (rows[middle].part <= index) {
        low = middle;
      } else {
        high = middle;
      }
    }
    final end = high < rows.length ? rows[high].part : parts.length;
    return parts.getRange(rows[low].part, end);
  }

  double reach(double room, {required bool back}) => back
      ? parts.fold(room, (far, part) => math.max(far, room - part.rect.left))
      : width;
}

final class _Group([final String? edge]) {
  final parts = <Part>[];
  double top = .infinity;
  double bottom = .negativeInfinity;

  double get tall => bottom < top ? 0 : bottom - top;

  void hold(double above, double below) {
    top = math.min(top, above);
    bottom = math.max(bottom, below);
  }
}

final class _Open(
  final int piece,
  final CssStyle style,
  final Shaped strut,
  final double shift,
  final _Group group,
  final BoxPart? part,
);

(double, double) leading(TextShaper shaper, CssStyle style) {
  final strut = shaper.strut(style);
  final tall = (shaper.lineHeight(style) * 64 + 1e-3).floorToDouble() / 64;
  final spare = (tall - strut.ascent - strut.descent) * 32;
  final half = (spare.truncateToDouble() / 64).floorToDouble();
  final above = strut.ascent + half;
  return (above, tall - above);
}

final class LinePlacer(
  var CssStyle base,
  final List<Piece> pieces,
  final TextShaper shaper,
  final InlineHost host,
  final double room, {
  final int leads = 0,
  var double before = 0,
}) {
  this : _usual = base;

  final CssStyle _usual;
  final _parts = <Part>[];
  final _rows = <Row>[];
  final _held = <int>[];
  var _groups = <_Group>[];
  var _open = <_Open>[];
  final _spots = <SpotPart>[];
  final _gone = <Part>[];
  var _filled = false;
  double _x = 0;
  double _own = 0;
  double _begun = 0;
  double _y = 0;

  InlineLines place(
    List<Line> lines, {
    String? align,
    String last = 'auto',
    double indent = 0,
    int? most,
    bool cut = false,
    bool halves = false,
    CssStyle? leading,
  }) {
    var (first, ending, wide) = (-1.0, 0.0, 0.0);
    (double, double) row(Line line, int index) => _line(
      line,
      line.forced && last != 'auto' ? last : align,
      fills: !line.forced || last == 'justify',
      indent: index == 0 ? indent : 0,
    );
    final shown = most == null || most >= lines.length
        ? lines
        : lines.take(most);
    for (final (index, line) in shown.indexed) {
      _lead(index == 0 ? leading : null);
      final start = _parts.length;
      final (baseline, right) = row(line, index);
      final more = shown.length < lines.length && index == shown.length - 1;
      if (halves) {
        if (right > room + 0.01) _halve(start, back: line.back);
      } else if (more || cut && right > room + 0.01) {
        line.back ? _cutBack(start) : _cut(start, right);
      }
      if (_filled) {
        if (first < 0) first = baseline;
        ending = baseline;
        _lined = true;
      }
      wide = math.max(wide, right);
    }
    final made = InlineLines(
      _parts.toList(),
      _y + _due,
      _lined ? math.max(0, first) : null,
      _lined ? ending : null,
      wide,
      _rows.toList(),
      const [],
      _gone,
    );
    if (shown.length < lines.length && pieces.any((one) => one.kind != .text)) {
      final from = _parts.length;
      _lead(null);
      lines.skip(shown.length).forEach((line) => row(line, shown.length));
      _drop(from, _parts.length);
    }
    return made;
  }

  void _drop(int from, int to) {
    _gone.addAll(_parts.getRange(from, to));
    _parts.removeRange(from, to);
  }

  void _lead(CssStyle? leading) {
    base = leading ?? _usual;
    if (leading != null || leads == 0) return;
    final from = pieces.length - leads;
    for (final (at, piece) in _held.indexed) {
      if (piece >= from) _held[at] = piece - from;
    }
  }

  double get bottom => _y;

  (double, double) add(
    Line line,
    double top,
    String? align, {
    required String last,
    required double indent,
    bool cut = false,
    CssStyle? leading,
  }) {
    _lead(leading);
    _y = top;
    final start = _parts.length;
    final (baseline, right) = _line(
      line,
      line.forced && last != 'auto' ? last : align,
      fills: !line.forced || last == 'justify',
      indent: indent,
    );
    if (cut && right > line.left + line.room! + 0.01) {
      line.back ? _cutBack(start, line.left) : _cut(start, right);
    }
    _lined = _lined || _filled;
    return (baseline, right);
  }

  InlineLines beside(List<Part> placed, Edges edges, List<Floated> floats) =>
      InlineLines(
        [..._parts, ...placed],
        _y + _due,
        _lined ? math.max(0, edges.first) : null,
        _lined ? edges.last : null,
        edges.wide,
        _rows,
        floats,
        _gone,
      );

  var _lined = false;

  bool _fills(Line line) => line.units.any((unit) {
    final piece = pieces[unit.piece];
    return switch (piece.kind) {
      .text =>
        unit.to > unit.from || unit.forced || piece.style.preserves(0x20),
      .atomic => true,
      _ => piece.edge && host.sides(piece.host).solid,
    };
  });

  (double, double) _line(
    Line line,
    String? align, {
    required bool fills,
    required double indent,
  }) {
    final room = line.room ?? this.room;
    final (part, top) = (_parts.length, _y);
    final hung = line.forced ? line.hung : 0;
    final slack = math.max(0.0, room - line.width - hung);
    final spare = room.isFinite ? slack : 0.0;
    final over = room.isFinite ? math.min(0.0, room - line.width) : 0.0;
    final around = align == 'space-around';
    final justified =
        around || align == 'space-between' || align == 'justify' && fills;
    final units = justified && !line.turned && !base.vertical
        ? stretched(pieces, line.units, shaper)
        : line.units;
    final spaces = justified
        ? units.fold(0, (sum, unit) => sum + unit.lead + _spaces(unit))
        : 0;
    final spread = spaces > 0 ? spare / (around ? spaces + 1 : spaces) : 0.0;
    _x = line.back ? over : indent;
    _x += switch (align) {
      'right' => spare,
      'space-around' when spaces > 0 => spread / 2,
      'space-between' when spaces > 0 => 0,
      'space-around' || 'space-between' => spare / 2,
      'end' => line.back ? 0 : spare,
      'start' || 'justify' when line.back => spare - spread * spaces,
      'center' => (spare * 32).floorToDouble() / 64,
      _ => 0,
    };
    _x += line.left;
    final root = _Group();
    _groups = [root];
    final strut = shaper.strut(base);
    _open = [_Open(-1, base, strut, 0, root, null)];
    final filled = _fills(line);
    _filled = false;
    if (filled) {
      final (above, below) = leading(shaper, base);
      root.hold(-above, below);
    }
    final right =
        (line.turned ? _turned(line, spread, indent) : _run(units, spread)) -
        line.hung;
    var baseline = _settle(filled);
    if (rubies) baseline += _annotate(part, top);
    _filled = filled;
    for (final spot in _spots) {
      _parts.add(
        spot..rect = .fromLTRB(spot.rect.left, top, spot.rect.left, _y),
      );
    }
    _spots.clear();
    _rows.add((part: part, top: top, bottom: _y));
    return (baseline, right);
  }

  late final bool rubies = pieces.any((piece) => isRuby(piece.host));
  double _due = 0;

  void _level(int start) {
    for (final beneath in const [false, true]) {
      final rubies = [
        for (final part in _parts.skip(start))
          if (part case AtomicPart(:final ruby?) when ruby.beneath == beneath)
            (part, ruby),
      ];
      if (rubies.length < 2) continue;
      final (base, gap) = rubies.fold(
        (0.0, 0.0),
        (most, held) =>
            (math.max(most.$1, held.$2.base), math.max(most.$2, held.$2.gap)),
      );
      for (final (part, ruby) in rubies) {
        part.lift = base + gap - ruby.base - ruby.gap;
      }
    }
  }

  double _annotate(int start, double top) {
    _level(start);
    var (over, under, high, low) = (0.0, 0.0, double.infinity, top);
    for (final part in _parts.skip(start)) {
      final (up, down) = reachIn(part, pieces, shaper);
      high = math.min(high, up);
      low = math.max(low, down);
      if (part case AtomicPart(:final ruby?)) {
        if (ruby.beneath) {
          under = math.max(under, down - _y);
        } else {
          over = math.max(over, top - up);
        }
      }
    }
    final free = high.isFinite ? math.max(0.0, high - top) : 0.0;
    final by = math.max(0.0, _due - free) + math.max(0.0, over - before);
    before = math.max(0, _y - low);
    _due = under;
    if (by == 0) return 0;
    for (final part in _parts.skip(start)) {
      part.lower(by);
    }
    _y += by;
    return by;
  }

  double _run(List<Unit> units, double spread) {
    final again = [..._held];
    _held.clear();
    for (final piece in again) {
      _enter(piece, first: false);
    }
    for (final unit in units) {
      _unit(unit, spread);
    }
    final right = _x;
    for (final state in _open.skip(1).toList().reversed) {
      _held.insert(0, state.piece);
      _leave(state, last: false);
    }
    return right;
  }

  double _turned(Line line, double spread, double indent) {
    final turned = TurnedLine(pieces, line, _held);
    final left = _x;
    for (final act in turned.acts) {
      if (act.unit case final unit?) {
        _unit(unit, spread, back: act.back);
      } else if (act.enters) {
        _enter(act.piece, first: act.edge);
      } else {
        _leave(_open.last, last: act.edge);
      }
    }
    _held
      ..clear()
      ..addAll(turned.held);
    return line.back ? line.left + indent + _x - left : _x;
  }

  int _spaces(Unit unit) {
    final Piece(:kind, :text) = pieces[unit.piece];
    if (kind != .text) return 0;
    if (unit.gaps case final gaps?) return gaps;
    final own = text.substring(unit.from, unit.to);
    return (unit.hangs ? own.trimRight() : own).codeUnits.where(widens).length;
  }

  double _settle(bool filled) {
    if (!filled) {
      for (final part in _groups.expand((group) => group.parts)) {
        part.rect = .fromLTRB(part.rect.left, _y, part.rect.right, _y);
      }
      return _y;
    }
    final root = _groups.first;
    var (top, bottom) = (root.top, root.bottom);
    for (final group in _groups.skip(1)) {
      if (group.edge == 'top') bottom = math.max(bottom, top + group.tall);
      if (group.edge == 'bottom') top = math.min(top, bottom - group.tall);
    }
    for (final group in _groups) {
      final by =
          _y -
          top +
          switch (group.edge) {
            'top' => top - group.top,
            'bottom' => bottom - group.bottom,
            _ => 0,
          };
      for (final part in group.parts) {
        part.rect = part.rect.translate(0, by);
        if (part is BoxPart) part.baseline += by;
        if (part is AtomicPart) part.baseline += by;
        if (part is TextPart) {
          part
            ..baseline += by
            ..around = _y - top;
        }
      }
    }
    final baseline = _y - top;
    _y += bottom - top;
    return baseline;
  }

  void _keep(Part part, _Group group) {
    _parts.add(part);
    group.parts.add(part);
  }

  (double, _Group) _shifted(CssStyle style, double above, double below) {
    final parent = _open.last;
    final size = parent.style.fontSize;
    double from(double by) => parent.shift + by;
    switch (style.map['vertical-align']) {
      case 'top' || 'bottom':
        final group = _Group(style.str('vertical-align'));
        _groups.add(group);
        return (0, group);
      case 'sub':
        return (from(size / 5 + 1), parent.group);
      case 'super':
        return (from(-size / 3 - 1), parent.group);
      case {'middle': final num half}:
        return (from((above - below) / 2 - half), parent.group);
      case 'text-top':
        return (from(above - parent.strut.ascent), parent.group);
      case 'text-bottom':
        return (from(parent.strut.descent - below), parent.group);
      case num() || List() || Map():
        final basis = shaper.lineHeight(style);
        final by = resolve(style.map['vertical-align'], basis);
        return (from(-by), parent.group);
      default:
        return (from(0), parent.group);
    }
  }

  void _enter(int piece, {required bool first}) {
    final Piece(host: box, :style) = pieces[piece];
    first = first || box.clones;
    final sides = host.sides(box);
    final strut = shaper.strut(style);
    final (above, below) = leading(shaper, style);
    final (shift, group) = _shifted(style, above, below);
    if (first) _x += sides.margin.left;
    final edge = sides.border + sides.padding;
    final part = BoxPart(piece, first: first)..baseline = shift;
    part.rect = .fromLTRB(
      _x,
      shift - strut.ascent - edge.top,
      _x,
      shift + strut.descent + edge.bottom,
    );
    _keep(part, group);
    group.hold(shift - above, shift + below);
    if (first) _x += edge.left;
    _open.add(_Open(piece, style, strut, shift, group, part));
  }

  void _leave(_Open state, {required bool last}) {
    final box = pieces[state.piece].host;
    final sides = host.sides(box);
    last = last || box.clones;
    if (last) _x += sides.padding.right + sides.border.right;
    final part = state.part!..last = last;
    part.rect = .fromLTRB(part.rect.left, part.rect.top, _x, part.rect.bottom);
    if (last) _x += sides.margin.right;
    _open.remove(state);
  }

  void _unit(Unit unit, double spread, {bool back = false}) {
    final piece = pieces[unit.piece];
    _x -= unit.lapped;
    _filled = _filled || piece.fills;
    switch (piece.kind) {
      case .open:
        _enter(unit.piece, first: piece.edge);
      case .close:
        _leave(_open.last, last: piece.edge);
      case .atomic:
        final (:size, :rise, :margin, :ruby) = host.atomic(piece.host);
        final (shift, group) = _shifted(
          piece.host.style,
          rise,
          size.height - rise,
        );
        final part = AtomicPart(unit.piece)
          ..ruby = ruby
          ..baseline = shift
          ..rect = margin.deflateRect(Offset(_x, shift - rise) & size);
        _keep(part, group);
        final (above, below) = ruby == null
            ? (rise, size.height - rise)
            : (ruby.above, ruby.below);
        group.hold(shift - above, shift + below);
        _x += size.width;
      case .text:
        _text(unit, piece, spread);
      case .float:
        break;
      case .spot:
        _spots.add(
          SpotPart(unit.piece, fresh: !_filled, back: back)
            ..rect = .fromLTWH(_x, 0, 0, 0),
        );
    }
  }

  void _text(Unit unit, Piece piece, double spread) {
    if (unit.forced) return;
    final state = _open.last;
    final wide = unit.tab
        ? _tabbed(piece.style)
        : unit.width + unit.space + spread * (_spaces(unit) + unit.lead);
    final last = _parts.lastOrNull;
    if (last is TextPart &&
        (unit.gaps == null ||
            stretches(piece.text.substring(unit.from, unit.to)) ==
                stretches(piece.text.substring(last.from, last.to))) &&
        last.piece == unit.piece &&
        last.rtl == unit.level.isOdd &&
        (last.rtl ? last.from == unit.to : last.to == unit.from) &&
        !unit.tab &&
        last.rect.right == _x) {
      if (piece.joints.contains(last.rtl ? unit.to : unit.from)) {
        _begun = _x;
        _own = 0;
      }
      _own += wide;
      last
        ..from = math.min(last.from, unit.from)
        ..to = math.max(last.to, unit.to)
        ..sign = unit.sign.isEmpty ? last.sign : unit.sign
        ..rect = .fromLTRB(
          last.rect.left,
          last.rect.top,
          _x = _begun + shaper.raised(_own, piece.style),
          last.rect.bottom,
        );
    } else if (!unit.tab && unit.to > unit.from) {
      _begun = _x;
      _own = wide;
      final part = TextPart(unit.piece, unit.from, unit.to)
        ..spread = spread
        ..before = unit.lead * spread
        ..rtl = unit.level.isOdd
        ..sign = unit.sign
        ..baseline = state.shift
        ..rect = .fromLTRB(
          _x,
          state.shift - state.strut.ascent,
          _x + shaper.raised(wide, piece.style),
          state.shift + state.strut.descent,
        );
      _x = part.rect.right;
      _keep(part, state.group);
    } else {
      _x += wide;
    }
    if (piece.style.lineHeight == null &&
        !piece.style.reads &&
        unit.to > unit.from) {
      var shaped = shaper.shape(piece.text, piece.style);
      if (shaped.mixed) {
        final own = piece.text.substring(unit.from, unit.to);
        shaped = shaper.shape(own, piece.style);
      }
      state.group.hold(state.shift - shaped.above, state.shift + shaped.below);
    }
  }

  double _tabbed(CssStyle style) => tabAt(shaper, style, _x);

  void _cut(int start, double right) {
    final sign = shaper.shape('…', base);
    final wide = sign.between(0, 1);
    final limit = math.max(0.0, room - wide);
    var end = math.min(right, limit);
    TextPart? model;
    for (var at = start; at < _parts.length; at++) {
      final part = _parts[at];
      if (part is! TextPart) {
        if (part.rect.right > limit) end = math.min(end, part.rect.left);
        continue;
      }
      final first = model == null;
      model ??= part;
      if (part.rect.right <= limit) {
        model = part;
        end = part.rect.right;
        continue;
      }
      final to = math.max(
        _fitting(part, limit - part.rect.left),
        first
            ? part.from + part.text(pieces).characters.first.length
            : part.from,
      );
      if (to > part.from) model = part;
      end = part.rect.left + placeIn(shaper, pieces, part, to);
      part.to = to;
      part.rect = .fromLTRB(
        part.rect.left,
        part.rect.top,
        end,
        part.rect.bottom,
      );
      _drop(at + 1, _parts.length);
      break;
    }
    if (model != null) _sign(end, wide, model);
  }

  void _sign(double at, double wide, TextPart model) {
    final strut = shaper.strut(base);
    _parts.add(
      TextPart(-1, 0, 1)
        ..led = !identical(base, _usual)
        ..baseline = model.around
        ..around = model.around
        ..rect = .fromLTWH(
          at,
          model.around - strut.ascent,
          wide,
          strut.ascent + strut.descent,
        ),
    );
  }

  void _cutBack(int start, [double from = 0]) {
    final wide = shaper.shape('…', base).between(0, 1);
    final limit = from + wide;
    var end = math.max(limit, _parts[start].rect.left);
    TextPart? model;
    for (var at = _parts.length - 1; at >= start; at--) {
      final part = _parts[at];
      if (part is! TextPart) {
        if (part is AtomicPart && part.rect.left < limit) {
          end = math.max(end, part.rect.right);
        }
        continue;
      }
      model ??= part;
      if (part.rect.left >= limit) {
        model = part;
        end = part.rect.left;
        continue;
      }
      final right = part.rect.right;
      if (part.rtl) {
        part.to = _fitting(part, right - limit);
        end = right - _along(shaper, pieces, part, part.to, whole: false);
      } else {
        part.from = _kept(part, right - limit);
        end = right - _along(shaper, pieces, part, part.to, whole: false);
      }
      if (part.to > part.from) model = part;
      part.rect = .fromLTRB(end, part.rect.top, right, part.rect.bottom);
      _drop(start, at);
      break;
    }
    if (model != null) _sign(end - wide, wide, model);
  }

  void _halve(int start, {required bool back}) {
    final wide = shaper.shape('…', base).between(0, 1);
    final texts = _parts.skip(start).whereType<TextPart>().toList();
    if (texts.isEmpty) return;
    if (back) {
      texts.sort((one, other) => other.rect.left.compareTo(one.rect.left));
    } else {
      texts.sort((one, other) => one.rect.left.compareTo(other.rect.left));
    }
    final from = back ? room - texts.first.rect.right : texts.first.rect.left;
    final free = room - from - wide;
    if (free <= 0) return;
    final kept = <TextPart>[];
    var (first, rest) = (free / 2, free / 2);
    for (final text in texts) {
      final part = _half(text, first, back: back, least: kept.isEmpty);
      if (part != null) kept.add(part);
      first -= part?.rect.width ?? 0;
      if (part == null || part.rect.width < text.rect.width) break;
    }
    rest += first;
    final ends = <TextPart>[];
    for (final text in texts.reversed) {
      final part = _half(text, rest, back: !back);
      if (part != null) ends.insert(0, part);
      rest -= part?.rect.width ?? 0;
      if (part == null || part.rect.width < text.rect.width) break;
    }
    _parts.removeWhere(texts.contains);
    var at = from;
    void put(TextPart part) {
      final size = part.rect.size;
      final left = back ? room - at - size.width : at;
      _parts.add(part..rect = Offset(left, part.rect.top) & size);
      at += size.width;
    }

    kept.forEach(put);
    _sign(back ? room - at - wide : at, wide, kept.last);
    at += wide;
    ends.forEach(put);
  }

  TextPart? _half(
    TextPart part,
    double wide, {
    required bool back,
    bool least = false,
  }) {
    var (from, to) = (part.from, part.to);
    final whole = part.rect.width <= wide + 0.01;
    if (!whole && part.rtl == back) {
      final one = part.text(pieces).characters.first.length;
      to = math.max(_fitting(part, wide), least ? from + one : from);
    } else if (!whole) {
      final one = part.text(pieces).characters.last.length;
      from = math.min(_kept(part, wide), least ? to - one : to);
    }
    if (from == to) return null;
    final piece = pieces[part.piece];
    final size = whole
        ? part.rect.width
        : shaper.shape(piece.text, piece.style).between(from, to);
    return TextPart(part.piece, from, to)
      ..rtl = part.rtl
      ..baseline = part.baseline
      ..around = part.around
      ..rect = part.rect.topLeft & Size(size, part.rect.height);
  }

  int _kept(TextPart part, double wide) {
    final piece = pieces[part.piece];
    final shaped = shaper.shape(piece.text, piece.style);
    var at = part.to;
    for (final char in part.text(pieces).characters.toList().reversed) {
      if (shaped.between(at - char.length, part.to) > wide + 0.01) break;
      at -= char.length;
    }
    return at;
  }

  int _fitting(TextPart part, double wide) {
    final piece = pieces[part.piece];
    final shaped = shaper.shape(piece.text, piece.style);
    var at = part.from;
    for (final char in part.text(pieces).characters) {
      if (shaped.between(part.from, at + char.length) > wide + 0.01) break;
      at += char.length;
    }
    return at;
  }
}

double placeIn(
  TextShaper shaper,
  List<Piece> pieces,
  TextPart part,
  int offset,
) {
  if (part.rtl) {
    return part.rect.width - _along(shaper, pieces, part, offset);
  }
  return _along(shaper, pieces, part, offset);
}

double _along(
  TextShaper shaper,
  List<Piece> pieces,
  TextPart part,
  int offset, {
  bool whole = true,
}) {
  if (whole && offset == part.to) return part.rect.width;
  if (part.ellipsis) return offset > part.from ? part.rect.width : 0;
  if (part.sign.isNotEmpty && offset > part.to) return part.rect.width;
  final piece = pieces[part.piece];
  final blanks = part.spread == 0
      ? 0
      : gapsIn(piece.text.substring(part.from, offset));
  return shaper.shape(piece.text, piece.style).between(part.from, offset) +
      (offset > part.from ? part.before : 0) +
      blanks * part.spread;
}

extension on Sides {
  bool get solid =>
      margin.left != 0 ||
      margin.right != 0 ||
      (border + padding).horizontal != 0;
}
