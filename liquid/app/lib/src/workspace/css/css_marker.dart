import 'dart:ui';

import 'css_box.dart';
import 'css_shape.dart';
import 'css_style.dart';
import 'css_value.dart';

const _symbols = {'disc', 'circle', 'square', ..._arrows};
const _arrows = {'disclosure-open', 'disclosure-closed'};
const _gap = 7;
const _arrowSize = 0.66;
const _arrowGap = 0.4;
const _greek = 'αβγδεζηθικλμνξοπρστυφχψω';
const _roman = [
  (1000, 'm'),
  (900, 'cm'),
  (500, 'd'),
  (400, 'cd'),
  (100, 'c'),
  (90, 'xc'),
  (50, 'l'),
  (40, 'xl'),
  (10, 'x'),
  (9, 'ix'),
  (5, 'v'),
  (4, 'iv'),
  (1, 'i'),
];

const _digits = {
  'arabic-indic': 0x660,
  'bengali': 0x9e6,
  'cambodian': 0x17e0,
  'devanagari': 0x966,
  'gujarati': 0xae6,
  'gurmukhi': 0xa66,
  'kannada': 0xce6,
  'khmer': 0x17e0,
  'lao': 0xed0,
  'malayalam': 0xd66,
  'mongolian': 0x1810,
  'myanmar': 0x1040,
  'oriya': 0xb66,
  'persian': 0x6f0,
  'tamil': 0xbe6,
  'telugu': 0xc66,
  'thai': 0xe50,
  'tibetan': 0xf20,
  'urdu': 0x6f0,
};

String _kind(CssStyle style) => switch (style.map['list-style-type']) {
  final String kind => kind,
  null => 'disc',
  _ => 'text',
};

bool _marks(Box item) =>
    item.marked && (item.markerText != null || _kind(item.base) != 'none');

bool marksInside(Box item) =>
    _marks(item) && item.base.str('list-style-position') == 'inside';

bool marksOutside(Box item) => _marks(item) && !marksInside(item);

bool isSymbol(Box item) =>
    item.markerText == null && _symbols.contains(_kind(item.base));

String _lettered(int number, String letters) {
  var text = '';
  for (var rest = number; rest > 0; rest = (rest - 1) ~/ letters.length) {
    text = letters[(rest - 1) % letters.length] + text;
  }
  return text;
}

String _inRoman(int number) {
  final text = StringBuffer();
  var rest = number;
  for (final (value, letters) in _roman) {
    for (; rest >= value; rest -= value) {
      text.write(letters);
    }
  }
  return '$text';
}

String _counted(String kind, int number) {
  const latin = 'abcdefghijklmnopqrstuvwxyz';
  if (kind == 'decimal-leading-zero') {
    return '${number < 0 ? '-' : ''}${'${number.abs()}'.padLeft(2, '0')}';
  }
  if (_digits[kind] case final zero?) {
    return '$number'.replaceAllMapped(
      RegExp('[0-9]'),
      (digit) => String.fromCharCode(zero + int.parse(digit[0]!)),
    );
  }
  if (number < 1) return '$number';
  return switch (kind) {
    'lower-alpha' || 'lower-latin' => _lettered(number, latin),
    'upper-alpha' || 'upper-latin' => _lettered(number, latin.toUpperCase()),
    'lower-greek' => _lettered(number, _greek),
    'lower-roman' when number < 4000 => _inRoman(number),
    'upper-roman' when number < 4000 => _inRoman(number).toUpperCase(),
    _ => '$number',
  };
}

String markerText(Box item) =>
    item.markerText ??
    switch (item.base.map['list-style-type']) {
      {'text': final String text} => text,
      _ => '${_counted(_kind(item.base), item.number)}. ',
    };

final _styles = Expando<CssStyle>();

bool _isFont(String key) =>
    key == 'color' || key == 'line-height' || key.startsWith('font-');

CssStyle markerStyle(Box item, CssStyle style) {
  if (item.markerStyle case final own?) return _made(item, style, own);
  return _styles[style] ??= _made(item, style, null);
}

String _before(CssStyle style) => style.rtl ? 'margin-right' : 'margin-left';
String _after(CssStyle style) => style.rtl ? 'margin-left' : 'margin-right';

CssStyle _made(Box item, CssStyle style, CssStyle? own) => CssStyle({
  for (final MapEntry(:key, :value) in style.map.entries)
    if (_isFont(key) ||
        key == 'direction' ||
        key == 'zoom' ||
        key == 'list-style-type' ||
        key.endsWith('-spacing'))
      key: value,
  if (own != null)
    for (final MapEntry(:key, :value) in own.map.entries)
      if (_isFont(key)) key: value,
  'white-space': 'pre',
  if (item.markerText == null)
    'font-features': [
      ['tnum', 1],
    ],
  if (isSymbol(item)) ...{
    'display': 'inline-block',
    if (_arrows.contains(_kind(style)))
      _after(style): _whole(own ?? style, _arrowGap / style.zoom)
    else ...{
      _before(style): -1,
      _after(style): (own ?? style).fontSize,
    },
  },
});

Box? markerShell(Box item) => item.markerStyle == null || !isSymbol(item)
    ? null
    : Box(
        markerTag,
        const {},
        CssStyle({
          for (final MapEntry(:key, :value) in item.markerStyle!.map.entries)
            if (_isFont(key)) key: value,
        }),
      );

double _whole(CssStyle style, double share) =>
    (style.fontSize * share * 64).floorToDouble() / 64;

double symbolWidth(CssStyle style, TextShaper shaper) =>
    _arrows.contains(_kind(style))
    ? _whole(style, _arrowSize)
    : _size(shaper.strut(style).ascent.round()) + 2;

double _size(int ascent) => ((ascent * 2 ~/ 3 + 1) ~/ 2).toDouble();

void paintSymbol(
  Canvas canvas,
  Offset baseline,
  CssStyle style,
  TextShaper shaper,
) {
  final ascent = shaper.strut(style).ascent.round();
  final paint = Paint()..color = style.colour;
  if (_arrows.contains(_kind(style))) {
    final side = _whole(style, _arrowSize);
    final turned = style.rtl && _kind(style) != 'disclosure-open';
    Offset at(double x, double y) =>
        baseline + Offset((turned ? 1 - x : x) * side, y * side - side);
    canvas.drawPath(
      Path()..addPolygon(
        _kind(style) == 'disclosure-open'
            ? [at(0, 0.07), at(0.5, 0.93), at(1, 0.07)]
            : [at(0, 0), at(0.86, 0.5), at(0, 1)],
        true,
      ),
      paint,
    );
    return;
  }
  final side = _size(ascent);
  final rect = Rect.fromLTWH(
    (baseline.dx + 1).roundToDouble(),
    (baseline.dy - ascent + 3 * (ascent - ascent * 2 ~/ 3) ~/ 2)
        .roundToDouble(),
    side,
    side,
  );
  switch (_kind(style)) {
    case 'square':
      canvas.drawRect(rect, paint);
    case 'circle':
      canvas.drawOval(rect, paint..style = .stroke);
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
  final style = markerStyle(item, item.style);
  if (isSymbol(item)) {
    final wide = symbolWidth(style, shaper);
    final away = _arrows.contains(_kind(style))
        ? wide + number(style.map[_after(style)])
        : shaper.strut(style).ascent.round() * 2.0 ~/ 3 + _gap + 1.0;
    final left = style.rtl ? away - wide : -away;
    paintSymbol(canvas, baseline + Offset(left, 0), style, shaper);
    return;
  }
  final text = shaper.shape(markerText(item), style, rtl: style.rtl);
  text.paint(canvas, baseline - Offset(style.rtl ? 0 : text.width, 0));
}
