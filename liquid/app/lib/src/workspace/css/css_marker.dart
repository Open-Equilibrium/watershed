import 'dart:ui';

import 'css_box.dart';
import 'css_shape.dart';
import 'css_style.dart';

const _symbols = {'disc', 'circle', 'square'};
const _gap = 7;

String _kind(CssStyle style) => style.str('list-style-type', 'disc');

bool marksInside(Box item) =>
    item.marked &&
    _kind(item.base) != 'none' &&
    item.base.str('list-style-position') == 'inside';

bool marksOutside(Box item) =>
    item.marked && _kind(item.base) != 'none' && !marksInside(item);

bool isSymbol(CssStyle style) => _symbols.contains(_kind(style));

String markerText(Box item) => '${item.number}. ';

final _styles = Expando<CssStyle>();

CssStyle markerStyle(CssStyle item) => _styles[item] ??= CssStyle({
  for (final MapEntry(:key, :value) in item.map.entries)
    if (key == 'color' ||
        key == 'list-style-type' ||
        key == 'line-height' ||
        key.startsWith('font-') ||
        key.endsWith('-spacing'))
      key: value,
  'white-space': 'pre',
  'font-features': [
    ['tnum', 1],
  ],
  if (isSymbol(item)) ...{
    'display': 'inline-block',
    'margin-left': -1,
    'margin-right': item.fontSize,
  },
});

double symbolWidth(CssStyle style, TextShaper shaper) =>
    _size(shaper.strut(style).ascent.round()) + 2;

double _size(int ascent) => ((ascent * 2 ~/ 3 + 1) ~/ 2).toDouble();

void paintSymbol(
  Canvas canvas,
  Offset baseline,
  CssStyle style,
  TextShaper shaper,
) {
  final ascent = shaper.strut(style).ascent.round();
  final side = _size(ascent);
  final rect = Rect.fromLTWH(
    (baseline.dx + 1).roundToDouble(),
    (baseline.dy - ascent + 3 * (ascent - ascent * 2 ~/ 3) ~/ 2)
        .roundToDouble(),
    side,
    side,
  );
  final paint = Paint()..color = style.colour;
  switch (_kind(style)) {
    case 'square':
      canvas.drawRect(rect, paint);
    case 'circle':
      canvas.drawOval(rect, paint..style = PaintingStyle.stroke);
    default:
      canvas.drawOval(rect, paint);
  }
}

void paintOutsideMarker(
  Canvas canvas,
  Offset baseline,
  Box item,
  TextShaper shaper,
) {
  if (_kind(item.style) == 'none') return;
  if (isSymbol(item.style)) {
    final away = shaper.strut(item.style).ascent.round() * 2 ~/ 3 + _gap + 1;
    paintSymbol(
      canvas,
      baseline - Offset(away.toDouble(), 0),
      item.style,
      shaper,
    );
    return;
  }
  final style = markerStyle(item.style);
  final text = shaper.shape(markerText(item), style);
  canvas.drawParagraph(
    text.paragraph,
    baseline - Offset(text.width, text.baseline),
  );
}
