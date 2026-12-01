import 'dart:typed_data';
import 'dart:ui';

import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/drawing.dart';
import 'package:liquid/src/whiteboard/ink_geometry.dart';
import 'package:liquid/src/workspace/pdf_notes.dart';

BridgeElement element({
  required BridgeElementKind kind,
  double x = 0,
  double y = 0,
  double w = 0,
  double h = 0,
  int page = 0,
  Uint8List? points,
  String text = '',
}) => BridgeElement(
  kind: kind,
  x: x,
  y: y,
  w: w,
  h: h,
  rotation: 0,
  color: 'text',
  width: 1,
  docPage: page,
  pen: BridgePen.ball,
  points: points ?? Uint8List(0),
  shape: BridgeShape.line,
  seed: 1,
  arrowhead: false,
  corners: Float64List(0),
  text: text,
  binding: const BridgeBinding(),
);

void main() {
  group('a page box', () {
    test('turns shown points into PDF points and back at every rotation', () {
      for (final rotation in [0, 90, 180, 270]) {
        final box = PdfBox(
          left: 10,
          bottom: 20,
          width: 300,
          height: 400,
          rotation: rotation,
        );
        final shown = rotation % 180 == 0
            ? const Size(300, 400)
            : const Size(400, 300);
        for (final at in [
          Offset.zero,
          Offset(shown.width, shown.height),
          const Offset(12.5, 30),
        ]) {
          expect(box.toShown(box.toPdf(at)), at, reason: 'rotation $rotation');
        }
      }
    });

    test('the shown top-left corner is the PDF corner that turns there', () {
      Offset corner(int rotation) => PdfBox(
        left: 10,
        bottom: 20,
        width: 300,
        height: 400,
        rotation: rotation,
      ).toPdf(Offset.zero);

      expect(corner(0), const Offset(10, 420));
      expect(corner(90), const Offset(10, 20));
      expect(corner(180), const Offset(310, 20));
      expect(corner(270), const Offset(310, 420));
    });
  });

  test('a match in PDF points is a rectangle on the shown page', () {
    const box = PdfBox(
      left: 0,
      bottom: 0,
      width: 100,
      height: 200,
      rotation: 0,
    );
    expect(
      shownRect(box, const Rect.fromLTWH(10, 10, 10, 20)),
      const Rect.fromLTRB(10, 170, 20, 190),
    );
  });

  test('notes go onto their own page, strokes as ink and text as text', () {
    final boxes = [
      const PdfBox(left: 0, bottom: 0, width: 100, height: 200, rotation: 0),
      const PdfBox(left: 0, bottom: 0, width: 100, height: 200, rotation: 0),
    ];
    final notes = pdfNotes(boxes, [
      element(
        kind: BridgeElementKind.stroke,
        x: 5,
        y: 5,
        w: 10,
        h: 10,
        page: 1,
        points: packPoints(const [InkPoint(0, 0), InkPoint(10, 10)]),
      ),
      element(
        kind: BridgeElementKind.text,
        x: 10,
        y: 10,
        w: 20,
        h: 10,
        text: 'Hi',
      ),
      element(kind: BridgeElementKind.shape, page: 1),
    ]);

    expect(notes.map((page) => page['index']), [0, 1]);
    expect(notes[0]['ink'], isEmpty);
    final text = (notes[0]['text'] as List).single as Map<String, Object?>;
    expect(text['rect'], [10.0, 180.0, 30.0, 190.0]);
    expect(text['text'], 'Hi');
    final ink = (notes[1]['ink'] as List).single as Map<String, Object?>;
    expect(ink['points'], [5.0, 195.0, 15.0, 185.0]);
    expect(notes[1]['text'], isEmpty);
  });
}
