import 'dart:typed_data';
import 'dart:ui';

import 'package:flutter_test/flutter_test.dart';

import 'css_conformance/cases.dart';
import 'css_conformance/compare.dart';
import 'css_conformance/pixels.dart';

const _line = Rect.fromLTWH(10, 10, 60, 20);
const _box = Rect.fromLTWH(10, 50, 60, 30);

typedef _Look = ({
  Offset text,
  double stem,
  Color ink,
  Color fill,
  Color ring,
  bool shadow,
  bool rule,
  double curve,
});

const _Look _page = (
  text: .zero,
  stem: 3,
  ink: Color(0xFF223344),
  fill: Color(0xFF88AACC),
  ring: Color(0xFF80A4C8),
  shadow: true,
  rule: true,
  curve: 8,
);

_Look _with({
  Offset text = .zero,
  double stem = 3,
  Color? ink,
  Color? fill,
  Color? ring,
  bool shadow = true,
  bool rule = true,
  double curve = 8,
}) => (
  text: text,
  stem: stem,
  ink: ink ?? _page.ink,
  fill: fill ?? _page.fill,
  ring: ring ?? _page.ring,
  shadow: shadow,
  rule: rule,
  curve: curve,
);

Future<Bitmap> _paint(_Look look) async {
  final recorder = PictureRecorder();
  final canvas = Canvas(recorder)..scale(2);
  canvas.drawColor(const Color(0xFFF8F8F4), .src);
  final ink = Paint()
    ..color = look.ink
    ..style = .stroke
    ..strokeWidth = look.stem;
  for (var letter = 0; letter < 4; letter++) {
    final from = _line.topLeft + look.text + Offset(4.0 + letter * 14, 3);
    canvas
      ..drawLine(from, from + const Offset(0, 14), ink)
      ..drawLine(from + const Offset(0, 1.5), from + const Offset(9, 1.5), ink);
  }
  final shape = RRect.fromRectAndRadius(_box, .circular(look.curve));
  if (look.shadow) {
    canvas.drawRRect(
      shape.shift(const Offset(0, 3)),
      Paint()
        ..color = const Color(0x40000000)
        ..maskFilter = const .blur(.normal, 4),
    );
  }
  canvas
    ..drawRRect(shape, Paint()..color = look.fill)
    ..drawRRect(
      shape.deflate(0.5),
      Paint()
        ..color = look.ring
        ..style = .stroke,
    );
  if (look.rule) {
    canvas.drawRect(
      const .fromLTWH(5, 94, 80, 0.5),
      Paint()..color = const Color(0xFF999999),
    );
  }
  final image = await recorder.endRecording().toImage(200, 200);
  final data = await image.toByteData();
  image.dispose();
  return Bitmap(200, 200, data!.buffer.asUint8List());
}

Bitmap _smoothed(Bitmap page) {
  final bytes = Uint8List.fromList(page.bytes);
  for (var at = 0; at < bytes.length; at += 4) {
    final left = page.bytes[at];
    final next = at + 4 < bytes.length ? page.bytes[at + 4] : left;
    if ((left - next).abs() <= 24) continue;
    for (var channel = 0; channel < 3; channel++) {
      final to = page.bytes[at + 4 + channel];
      bytes[at + channel] += ((to - bytes[at + channel]) * 0.12).round();
    }
  }
  return Bitmap(page.width, page.height, bytes);
}

Set<String> _found(Bitmap want, Bitmap got) => {
  for (final spot in PixelJudge(
    want,
    got,
    [_line],
    boxes: const [_box],
  ).judge())
    spot.kind,
};

Bitmap _blank(int width, int height) =>
    Bitmap(width, height, Uint8List(width * height * 4));

Snapshot _painted(List<List<int?>>? paint) =>
    (head: '400', elements: const [], paint: paint);

void main() {
  test('a picture that is missing or cut short never passes', () {
    final page = [_blank(20, 40), _blank(20, 10)];
    expect(uncompared(page, page), isNull);
    expect(uncompared(page, [_blank(20, 40), _blank(20, 12)]), isNull);
    expect(
      uncompared(page, [_blank(20, 40)]),
      const Rect.fromLTWH(0, 40, 20, 10),
    );
    expect(
      uncompared(page, [_blank(14, 40), _blank(14, 10)]),
      const Rect.fromLTWH(14, 0, 6, 50),
    );
    expect(() => uncompared(const [], page), throwsStateError);
    expect(() => uncompared(page, const []), throwsStateError);
  });

  test('a painted case compares every point of both sides', () {
    Iterable<String> found(List<List<int?>>? want, List<List<int?>>? got) =>
        differences(
          [_painted(want)],
          [_painted(got)],
        ).map((found) => found.text);
    const black = [
      [0, 0],
    ];
    expect(found(black, black), isEmpty);
    expect(found(const [], black), hasLength(1));
    expect(found(black, const []), hasLength(1));
    expect(
      found(black, const [
        [0],
      ]),
      hasLength(1),
    );
    expect(found(black, null), hasLength(1));
    expect(
      found(const [
        [0xffffff],
      ], const []),
      isEmpty,
    );
  });

  test('a listed case may differ in what is listed only, and must', () {
    final listed = knownOnLinux(const [
      'text a: layout and painting: other fonts',
      'hyphens b: lines, layout and painting: no hyphens',
    ]);
    expect(listed, {
      'text a': {Kind.layout, Kind.painting},
      'hyphens b': {Kind.lines, Kind.layout, Kind.painting},
    });
    expect(() => knownOnLinux(const ['text a: layout']), throwsFormatException);
    expect(() => knownOnLinux(const ['a: words: why']), throwsArgumentError);
    const line = Rect.fromLTWH(0, 0, 9, 9);
    Snapshot page(String name, List<Rect> lines, [int colour = 0]) => (
      head: '400',
      elements: [(name: name, box: line, lines: lines)],
      paint: [
        [colour],
      ],
    );
    final want = page('p', const [line]);
    String? fault(Snapshot got, Set<Kind> kinds) =>
        unlike(differences([want], [got]), kinds);
    final moved = page('p', [line.shift(const Offset(3, 0))]);
    final painted = page('p', const [line], 0xffffff);
    const every = {Kind.layout, Kind.painting};
    expect(fault(want, const {}), isNull);
    expect(fault(moved, const {.layout}), isNull);
    expect(fault(moved, const {.painting}), contains('p text'));
    expect(fault(painted, const {.painting}), isNull);
    expect(fault(painted, every), contains('matches Chromium now in layout'));
    expect(fault(page('p', const [line, line]), every), contains('p text'));
    expect(fault(page('b', const [line]), every), contains('p, Liquid b'));
    expect(fault(want, every), contains('layout and painting'));
  });

  final faults = {
    'bolder text': _with(stem: 3.4),
    'text 1 px to the right': _with(text: const Offset(1, 0)),
    'text 1 px down': _with(text: const Offset(0, 1)),
    'a text colour off by 3': _with(ink: const Color(0xFF253647)),
    'a fill off by 3': _with(fill: const Color(0xFF8BADCF)),
    'a border off by 3': _with(ring: const Color(0xFF83A7CB)),
    'a missing shadow': _with(shadow: false),
    'a missing line': _with(rule: false),
    'a square corner': _with(curve: 0),
  };
  for (final MapEntry(key: name, value: look) in faults.entries) {
    test('finds $name', () async {
      expect(_found(await _paint(_page), await _paint(look)), isNotEmpty);
    });
  }

  test('finds nothing where only edges are smoothed differently', () async {
    final page = await _paint(_page);
    expect(_found(page, page), isEmpty);
    expect(_found(page, _smoothed(page)), isEmpty);
  });
}
