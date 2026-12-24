import 'dart:math' as math;

import 'css_box.dart';
import 'css_lines.dart';
import 'css_shape.dart';
import 'css_style.dart';
import 'css_value.dart';

typedef Rule = ({Box box, bool inline, List<String> lines});

typedef Ruled = ({
  CssStyle style,
  double top,
  double thick,
  bool over,
  bool through,
});

List<Rule> rulesOn(Box host, Box text) => [
  for (
    Box? up = host;
    up != null && !identical(up, text.parent);
    up = up.parent
  )
    if (_lines(up) case final lines?) (box: up, inline: true, lines: lines),
];

List<Rule> rulesAround(Box container) {
  final made = <Rule>[];
  var beside = false;
  for (Box? up = container; up != null; up = up.parent) {
    if (_lines(up) case final lines?) {
      made.add((box: up, inline: false, lines: lines));
    }
    if (up.style.loose || up.style.reads) break;
    beside = up.tag == rubyTag || beside && _flowing(up);
    final item = up.parent?.style.lays ?? false;
    if (!item && up.style.inlined && !beside) break;
  }
  return made;
}

bool _flowing(Box box) => const {'inline', 'ruby'}.contains(box.style.display);

List<String>? _lines(Box box) {
  final words = box.style.str('text-decoration-line', 'none');
  return words == 'none' ? null : words.split(' ');
}

CssStyle styleOf(Box text, TextPart part) => part.ellipsis
    ? (part.led ? text.parent!.leading : null) ?? text.parent!.style
    : text.drawn[part.piece].style;

Iterable<Ruled> ruled(
  TextShaper shaper,
  Box text,
  TextPart part,
  List<Rule> rules,
  Map<Box, BoxPart> open,
) sync* {
  final container = text.parent!;
  final host = part.ellipsis ? container : text.drawn[part.piece].host;
  double? seat(Box box) => switch (open[box]) {
    final start? => start.baseline - start.down + part.down,
    null => null,
  };
  final own = styleOf(text, part);
  final top = (seat(host) ?? part.around) - shaper.strut(own).ascent;
  final flips =
      own.vertical && const {'ja', 'ko'}.contains(own.locale?.languageCode);
  for (final (:box, :inline, :lines) in rules.reversed) {
    final leads = part.led || part.piece >= text.pieces!.length;
    CssStyle look(Box box) => (leads ? box.leading : null) ?? box.style;
    final style = look(box);
    final ruler = inline ? style : look(container);
    final font = shaper.strut(ruler);
    final baseline = inline ? seat(box) ?? part.baseline : part.around;
    final given = style.map['text-decoration-thickness'];
    final size = ruler.fontSize;
    final thick = given is num || given is List
        ? math.max(1.0, resolve(given, style.fontSize).roundToDouble())
        : math.max(1.0, size / 10);
    final offset = style.map['text-underline-offset'];
    final far = offset is num || offset is List
        ? resolve(offset, style.fontSize)
        : null;
    final gap = !own.vertical
        ? far?.roundToDouble()
        : flips
        ? far?.ceilToDouble()
        : far?.floorToDouble();
    final under = own.vertical
        ? baseline + font.descent + 1
        : baseline + font.under(size);
    final usual = own.vertical ? 0.0 : (thick / 2).ceilToDouble();
    for (final line in lines) {
      final through = line == 'line-through';
      final over = !through && (line == 'overline') != flips;
      final y = switch (line) {
        'underline' when flips => top - 1 - (gap ?? 0) - thick.floorToDouble(),
        'underline' => under + (gap ?? math.max(own.vertical ? 0 : 1, usual)),
        'overline' when flips => under,
        'overline' => top - thick.floorToDouble(),
        _ => top + 2 * font.letterAscent / 3 - thick / 2,
      };
      yield (style: style, top: y, thick: thick, over: over, through: through);
    }
  }
}

(double, double) bandOf(Ruled line) {
  final (:style, :top, thick: full, :over, through: _) = line;
  final thick = full.floorToDouble();
  final (up, down) = switch (style.str('text-decoration-style', 'solid')) {
    'double' => over ? (thick + 1, thick) : (0.0, 2 * thick + 1),
    'wavy' => over ? (2.5 * thick + 0.5, 0.0) : (0.5, 2.5 * thick + 1),
    _ => (0.0, thick),
  };
  return (top - up, top + down);
}
