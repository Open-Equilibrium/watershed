import 'package:flutter/widgets.dart';

@immutable
class LinePiece {
  const LinePiece(this.length, [this.style, this.tag])
    : chip = null,
      drawn = null,
      hidden = false,
      passed = false,
      baseline = false;

  const LinePiece.hidden(this.length)
    : style = null,
      chip = null,
      drawn = null,
      tag = null,
      hidden = true,
      passed = false,
      baseline = false;

  const LinePiece.chip(
    this.length,
    Widget this.chip, {
    this.tag,
    this.baseline = false,
  }) : style = null,
       drawn = null,
       hidden = false,
       passed = false;

  const LinePiece.drawn(String this.drawn, this.style, {this.passed = false})
    : length = 0,
      chip = null,
      tag = null,
      hidden = false,
      baseline = false;

  final int length;
  final TextStyle? style;
  final Widget? chip;
  final String? drawn;
  final Object? tag;
  final bool hidden;
  final bool passed;
  final bool baseline;

  bool get whole => hidden || chip != null;

  int get width => hidden
      ? 0
      : chip != null
      ? 1
      : drawn?.length ?? length;

  @override
  bool operator ==(Object other) =>
      other is LinePiece &&
      other.length == length &&
      other.style == style &&
      other.chip == chip &&
      other.drawn == drawn &&
      other.tag == tag &&
      other.hidden == hidden &&
      other.passed == passed &&
      other.baseline == baseline;

  @override
  int get hashCode =>
      Object.hash(length, style, chip, drawn, tag, hidden, passed, baseline);
}

@immutable
class LineLook {
  const LineLook({
    this.pieces = const [],
    this.lead = 0,
    this.style,
    this.direction,
    this.color,
    this.padding = EdgeInsets.zero,
    this.frame,
    this.wrap,
    this.caret = true,
  });

  final List<LinePiece> pieces;
  final int lead;
  final TextStyle? style;
  final TextDirection? direction;
  final Color? color;
  final EdgeInsetsGeometry padding;
  final Widget Function(Widget text)? frame;
  final bool? wrap;
  final bool caret;

  @override
  bool operator ==(Object other) =>
      other is LineLook &&
      _same(other.pieces, pieces) &&
      other.lead == lead &&
      other.style == style &&
      other.direction == direction &&
      other.color == color &&
      other.padding == padding &&
      other.frame == frame &&
      other.wrap == wrap &&
      other.caret == caret;

  static bool _same(List<LinePiece> a, List<LinePiece> b) {
    if (identical(a, b)) return true;
    if (a.length != b.length) return false;
    for (var i = 0; i < a.length; i++) {
      if (a[i] != b[i]) return false;
    }
    return true;
  }

  @override
  int get hashCode => Object.hash(
    Object.hashAll(pieces),
    lead,
    style,
    direction,
    color,
    padding,
    frame,
    wrap,
    caret,
  );
}

class LineMap {
  LineMap(LineLook look, this.text) : lead = look.lead, caret = look.caret {
    var start = 0;
    var at = 0;
    void put(LinePiece piece) {
      final length = piece.length.clamp(0, text.length - start);
      if (length == 0 && (piece.length > 0 || piece.width == 0)) return;
      _pieces.add((piece: piece, start: start, end: start + length, at: at));
      start += length;
      at += piece.length > length && !piece.whole ? length : piece.width;
    }

    look.pieces.forEach(put);
    if (start < text.length) put(LinePiece(text.length - start));
    drawn = at;
  }

  final String text;
  final int lead;
  final bool caret;
  final _pieces = <({LinePiece piece, int start, int end, int at})>[];
  late final int drawn;

  int toDrawn(int column) {
    for (final (:piece, :start, :end, :at) in _pieces) {
      if (column > end) continue;
      if (column == end && (start < end || piece.passed)) continue;
      if (piece.hidden || column <= start) return at;
      if (piece.chip != null) {
        return column - start < end - column ? at : at + 1;
      }
      return at + column - start;
    }
    return drawn;
  }

  int toColumn(int place) {
    var column = text.length;
    for (final (:piece, :start, :end, :at) in _pieces) {
      if (piece.hidden) {
        if (place > at) continue;
      } else if (piece.chip != null) {
        if (place > at) continue;
      } else if (piece.drawn case final drawn?) {
        if (place >= at + drawn.length) continue;
      } else if (place > at + end - start) {
        continue;
      } else {
        column = start + place - at;
        break;
      }
      column = start;
      break;
    }
    return column < lead ? lead.clamp(0, text.length) : column;
  }

  TextAffinity? sideOf(int place) {
    for (final (:piece, start: _, end: _, :at) in _pieces) {
      if (piece.length > 0 || place < at || place > at + piece.width) continue;
      return (place - at) * 2 < piece.width
          ? TextAffinity.upstream
          : TextAffinity.downstream;
    }
    return null;
  }

  Iterable<(Object, TextRange)> get tagged sync* {
    for (final (:piece, :start, :end, at: _) in _pieces) {
      if (piece.tag case final tag?) {
        yield (tag, TextRange(start: start, end: end));
      }
    }
  }

  int snapped(int column, {required bool forward}) {
    if (column < lead) return lead.clamp(0, text.length);
    for (final (:piece, :start, :end, at: _) in _pieces) {
      if (start < column && column < end && piece.whole) {
        return forward ? end : start;
      }
    }
    return column;
  }

  TextSpan span(TextStyle style, void Function(Object tag, bool over) hover) =>
      TextSpan(
        style: style,
        children: [
          for (final (:piece, :start, :end, at: _) in _pieces)
            if (piece.chip case final chip?)
              WidgetSpan(
                alignment: piece.baseline
                    ? PlaceholderAlignment.baseline
                    : PlaceholderAlignment.middle,
                baseline: TextBaseline.alphabetic,
                child: chip,
              )
            else if (!piece.hidden)
              TextSpan(
                text: piece.drawn ?? text.substring(start, end),
                style: piece.style,
                mouseCursor: piece.tag == null
                    ? MouseCursor.defer
                    : SystemMouseCursors.click,
                onEnter: switch (piece.tag) {
                  final tag? => (_) => hover(tag, true),
                  null => null,
                },
                onExit: switch (piece.tag) {
                  final tag? => (_) => hover(tag, false),
                  null => null,
                },
              ),
        ],
      );

  String get plain => [
    for (final (:piece, :start, :end, at: _) in _pieces)
      if (piece.chip != null)
        '\uFFFC'
      else if (!piece.hidden)
        piece.drawn ?? text.substring(start, end),
  ].join();
}
