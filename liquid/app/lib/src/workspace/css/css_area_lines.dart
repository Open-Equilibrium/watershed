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

typedef AreaText = ({TextStyle style, TextStyle? hint, TextAlign side});

final class AreaLines extends CustomPainter {
  AreaLines(this.box, this.shaper, this.text, this.scroll, this.look)
    : super(repaint: Listenable.merge([text, scroll]));

  final Box box;
  final TextShaper shaper;
  final TextEditingController text;
  final ScrollController scroll;
  final AreaText look;

  TextPainter _set(String words, TextStyle style, CssStyle own) => TextPainter(
    text: shaper.written(words, own, style),
    textDirection: box.style.rtl ? TextDirection.rtl : TextDirection.ltr,
    textAlign: look.side,
    strutStyle: StrutStyle.fromTextStyle(style, forceStrutHeight: true),
  );

  @override
  void paint(Canvas canvas, Size size) {
    final written = text.text;
    final style = written.isEmpty ? look.hint : look.style;
    final words = written.isEmpty ? box.word('placeholder') ?? '' : written;
    if (style == null || words.isEmpty) return;
    final given = written.isEmpty ? box.placeholder! : box.style;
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
                own.computeDistanceToActualBaseline(TextBaseline.alphabetic),
          ),
        )
        ..dispose();
    }
    whole.dispose();
  }

  @override
  bool shouldRepaint(AreaLines old) => true;
}
