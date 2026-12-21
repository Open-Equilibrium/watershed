import 'dart:math';
import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/whiteboard/board.dart';
import 'package:liquid/src/whiteboard/board_controller.dart';
import 'package:liquid/src/whiteboard/ink_geometry.dart';
import 'package:liquid/src/whiteboard/shape_snap.dart';

const _tolerance = 8.0;

const _angleTolerance = 0.05;

List<Offset> _stroke(
  List<Offset> local,
  Random random, {
  Offset centre = Offset.zero,
  double angle = 0,
}) {
  final c = cos(angle), s = sin(angle);
  return [
    for (final p in local)
      centre +
          Offset(p.dx * c - p.dy * s, p.dx * s + p.dy * c) +
          Offset(random.nextDouble() * 4 - 2, random.nextDouble() * 4 - 2),
  ];
}

List<Offset> _ellipse(double a, double b) => [
  for (var i = 0; i <= 72; i++)
    Offset(a * cos(i * pi / 36), b * sin(i * pi / 36)),
];

void main() {
  test('ink past the core\'s 10,000 points goes as joined strokes', () {
    final ink = [for (var at = 0; at < 25000; at++) InkPoint(at.toDouble(), 0)];
    final pieces = splitInk(ink);
    expect(pieces, hasLength(3));
    expect(pieces.every((piece) => piece.length <= maxStrokePoints), isTrue);
    expect(pieces.first.first, ink.first);
    expect(pieces.last.last, ink.last);
    for (var at = 1; at < pieces.length; at++) {
      expect(pieces[at].first, pieces[at - 1].last, reason: 'no gap between');
    }
    expect(splitInk(ink.take(10)), hasLength(1));
  });

  test('a custom color is kept per tool and comes back after a restart', () {
    final before = BoardTools()..customInks[BoardTool.pen] = '#123456';
    final after = BoardTools()..restore(before.toJson());
    expect(after.customInks, {BoardTool.pen: '#123456'});
  });

  const centre = Offset(300, 200);

  test('snaps an ellipse and keeps its turn', () {
    final shape = snapShape(
      _stroke(
        _ellipse(120, 60),
        Random(4),
        centre: centre,
        angle: 25 * pi / 180,
      ),
    );
    expect(shape?.kind, SnapKind.ellipse);
    expect((shape!.center - centre).distance, lessThan(_tolerance));
    expect(shape.width, closeTo(240, _tolerance));
    expect(shape.height, closeTo(120, _tolerance));
    expect(shape.rotation, closeTo(25 * pi / 180, _angleTolerance));
  });

  test('unpackPoints rejects a partial point', () {
    expect(() => unpackPoints(Uint8List(13)), throwsFormatException);
  });
}
