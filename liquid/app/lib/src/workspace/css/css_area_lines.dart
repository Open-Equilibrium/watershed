import 'dart:math' as math;

import 'package:flutter/widgets.dart';

import 'css_box.dart';
import 'css_control.dart';
import 'css_kinds.dart';
import 'css_shape.dart';
import 'css_space.dart';
import 'css_style.dart';

bool splitsDots(Box box, TextShaper shaper) {
  final line = shaper.lineHeight(box.style);
  return box.tag == 'textarea' && (line - line.roundToDouble()).abs() > 1 / 64;
}

TextStyle areaStyle(Box box, TextShaper shaper, CssStyle style) => style.text(
  shaper.ink.fonts,
  height: shaper.lineHeight(box.style) / math.max(box.style.fontSize, 1 / 64),
);

final class const AreaSize._({
  required final String words,
  required final CssStyle style,
  required final Size room,
  required final Size range,
  required final double tall,
  required final double least,
}) {
  factory(Box box, TextShaper shaper, String words) {
    final (style, room) = (box.style, box.contentRect.size);
    final text = words.isEmpty ? box.word('placeholder') ?? '' : words;
    final own = words.isEmpty ? box.placeholder ?? style : style;
    final look = areaStyle(box, shaper, own);
    final lines = TextPainter(
      text: shaper.written(text, own, look),
      textDirection: style.rtl ? .rtl : .ltr,
      strutStyle: .fromTextStyle(look, forceStrutHeight: true),
    )..layout(maxWidth: style.nowrap ? .infinity : room.width);
    final line = shaper.lineHeight(style);
    final high = line * math.max(1, lines.computeLineMetrics().length);
    final wide = lines.width;
    lines.dispose();
    return ._(
      words: words,
      style: style,
      room: room,
      range: Size(
        math.max(0, wide - room.width),
        math.max(0, high - room.height),
      ),
      tall: high + box.padding.vertical,
      least: controlSize(box, .area, shaper).$1.height + box.padding.vertical,
    );
  }

  bool fits(Box box, String words) =>
      words == this.words &&
      identical(box.style, style) &&
      box.contentRect.size == room;
}

typedef AreaText = ({TextStyle style, TextStyle? hint, TextAlign side});

final class AreaLines(
  final Box box,
  final TextShaper shaper,
  final TextEditingController text,
  final ScrollController scroll,
  final AreaText look,
) extends CustomPainter {
  this : super(repaint: .merge([text, scroll]));

  TextPainter _set(String words, TextStyle style, CssStyle own) => TextPainter(
    text: shaper.written(words, own, style),
    textDirection: box.style.rtl ? .rtl : .ltr,
    textAlign: look.side,
    strutStyle: .fromTextStyle(style, forceStrutHeight: true),
  );

  @override
  void paint(Canvas canvas, Size size) {
    final written = text.text;
    final style = written.isEmpty ? look.hint : look.style;
    final words = written.isEmpty ? box.word('placeholder') ?? '' : written;
    if (style == null || words.isEmpty) return;
    final given = written.isEmpty ? box.placeholder! : box.style;
    if (written.isEmpty) {
      canvas.saveLayer(
        null,
        Paint()..color = Color.fromRGBO(0, 0, 0, given.opacity),
      );
    }
    final high = (shaper.lineHeight(box.style) * 64).floorToDouble() / 64;
    final wide = size.width - caretGap - box.style.zoom;
    final whole = _set(words, style, given)
      ..layout(minWidth: wide, maxWidth: wide);
    final offset = scroll.hasClients ? scroll.offset : 0.0;
    final first =
        box.contentRect.top +
        textBaseline(shaper.lineHeight(box.style), shaper.strut(box.style)) -
        offset;
    final (seat, here) = (seatOf(box).dy, box.childPlace.dy);
    var from = 0;
    for (final line in whole.computeLineMetrics()) {
      if (from >= words.length) break;
      final range = whole.getLineBoundary(TextPosition(offset: from));
      final part = words.substring(range.start, range.end);
      from = range.end;
      if (from < words.length && words[from] == '\n') from++;
      final down = first + line.lineNumber * high;
      if (down < -high) continue;
      if (down - high * 2 > box.size.height) break;
      final own = _set(part.trimRight(), style, given)..layout();
      own
        ..paint(
          canvas,
          Offset(
            line.left,
            (seat + down).roundToDouble() -
                seat -
                here -
                own.computeDistanceToActualBaseline(.alphabetic),
          ),
        )
        ..dispose();
    }
    whole.dispose();
    if (written.isEmpty) canvas.restore();
  }

  @override
  bool shouldRepaint(AreaLines old) => true;
}
