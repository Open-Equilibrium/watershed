import 'dart:ui' show Picture;

import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/workspace/css/css_bitmap.dart';
import 'package:liquid/src/workspace/css/css_canvas.dart';
import 'package:liquid/src/workspace/css/css_fonts.dart';
import 'package:liquid/src/workspace/css/css_ink.dart';
import 'package:liquid/src/workspace/css/css_limits.dart';

import 'css_kit.dart';

const _block = {'display': 'block', 'width': 40, 'height': 40};
const _photo = <Object?>[47, 'photo.png', 0, 0, 4, 4];
const _spot = Rect.fromLTWH(0, 0, 1, 1);

AppInk _ink([bool Function(String name)? settled]) => AppInk(
  fonts: CssFonts(),
  images: (_) => null,
  settled: settled ?? (_) => true,
);

final class _Counted() implements Canvas {
  var drawn = 0;
  var saved = 0;

  @override
  void save() => saved++;

  @override
  void restore() => saved--;

  @override
  void drawRect(Rect rect, Paint paint) => drawn++;

  @override
  void drawPicture(Picture picture) => drawn++;

  @override
  dynamic noSuchMethod(Invocation invocation) => null;
}

void main() {
  test('one budget ends a drawing with every saved state restored', () {
    final canvas = _Counted();
    _ink().onto(canvas, (canvas) {
      for (;;) {
        canvas
          ..save()
          ..drawRect(_spot, Paint());
      }
    });
    expect(canvas.drawn, inInclusiveRange(1, maxWork));
    expect(canvas.saved, 0);
  });

  test('a picture that is drawn again costs again', () {
    final (ink, canvas) = (_ink(), _Counted());
    final picture = ink.record((canvas) {
      for (var i = 0; i < 1000; i++) {
        canvas.drawRect(_spot, Paint());
      }
    });
    ink.onto(canvas, (canvas) {
      for (;;) {
        canvas.drawPicture(picture);
      }
    });
    expect(canvas.drawn, inInclusiveRange(1, maxWork ~/ 1000));
    picture.dispose();
  });

  test('all that is recorded ahead shares one budget', () {
    final ink = _ink();
    int recorded() {
      var spent = 0;
      for (var box = 0; box < 2000; box++) {
        ink.record((_) {
          for (;;) {
            ink.spend(maxWork ~/ 200);
            spent += maxWork ~/ 200;
          }
        }).dispose();
      }
      return spent;
    }

    expect(recorded(), maxWork);
    ink.renew();
    expect(recorded(), maxWork);
  });

  test('large layers and fills cost more than small ones', () {
    int fits(void Function(Canvas canvas) draw) {
      var fitted = 0;
      _ink().onto(_Counted(), (canvas) {
        for (;;) {
          draw(canvas);
          fitted++;
        }
      });
      return fitted;
    }

    const wall = Rect.fromLTWH(0, 0, 2000, 2000);
    void layer(Canvas canvas, Rect rect) => canvas
      ..saveLayer(null, Paint())
      ..drawRect(rect, Paint())
      ..restore();
    expect(
      fits((canvas) => canvas.drawRect(wall, Paint())),
      lessThan(fits((canvas) => canvas.drawRect(_spot, Paint())) ~/ 100),
    );
    expect(
      fits((canvas) => layer(canvas, wall)),
      lessThan(fits((canvas) => layer(canvas, _spot)) ~/ 10),
    );
  });

  test('tiles keep a real scale after the budget is gone', () {
    final ink = _ink();
    for (var tile = 0; tile < 2000; tile++) {
      final scale = ink.tileScale(const Size(4000, 3000));
      expect(scale.isFinite && scale > 0, isTrue);
    }
  });

  test('a canvas waits for a picture, but not for ever', () {
    final bitmap = CanvasBitmap();
    final ink = _ink((_) => false);
    final waiting = picturesOf(_photo).toList();
    expect(waiting, ['photo.png']);
    for (var turn = 0; turn < maxWaitingDraws; turn++) {
      expect(bitmap.draw(const Size(4, 4), _photo, ink), isFalse);
    }
    expect(bitmap.draw(const Size(4, 4), _photo, ink), isTrue);
    expect(bitmap.image, isNotNull);
    bitmap.dispose();
    expect(bitmap.image, isNull);
  });

  testWidgets('what a box drew is given back when the box leaves', (
    tester,
  ) async {
    final kit = CssKit(tester);
    final canvas = el('canvas', 1, 0, [], {
      'draw': {'canvas': 0},
    });
    await kit.show(el('html', 0, 0, [canvas]), [_block]);
    kit.draw(const []);
    await tester.pump();
    Picture drawing() => kit.state.scene.canvases.single.drawing!.$1;
    final first = drawing();
    expect(first.debugDisposed, isFalse);
    kit.draw(const []);
    await tester.pump();
    final second = drawing();
    expect((first.debugDisposed, second.debugDisposed), (true, false));
    kit.answer(el('html', 0, 0, [canvas]), [_block]);
    await tester.pump();
    expect(second.debugDisposed, isFalse);
    kit.answer(el('html', 0, 0, [el('p', 2, 0)]), [_block]);
    await tester.pump();
    expect(second.debugDisposed, isTrue);
    kit.answer(el('html', 0, 0, [canvas]), [_block]);
    await tester.pump();
    kit.draw(const []);
    await tester.pump();
    final last = drawing();
    await tester.pumpWidget(const SizedBox());
    expect(last.debugDisposed, isTrue);
  });
}
