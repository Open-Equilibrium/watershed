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
List<Object?> _fills(int times) => [
  for (var i = 0; i < times; i++) ...[25, 0, 0, 4000, 4000],
];
Map<String, Object?> _painted(List<(int, int, int)> canvases) => {
  'draws': [
    for (final (turn, id, times) in canvases) [turn, id, 40, 40, _fills(times)],
  ],
};
Map<String, Object?> _board(int id) => el('canvas', id, 1, [], {'ref': id});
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
    final draws = CanvasDraws(shown: (_) => null);
    final ink = _ink((_) => false);
    const many = 100;
    final photo = [for (var i = 0; i < many; i++) ..._photo];
    expect(DrawParts.of(photo).pictures, {'photo.png'});
    Set<int> drawn() => (draws..add(-1, const Size(4, 4), photo)).flush(ink);
    for (var turn = 0; turn < maxDrawCommands ~/ (many + 1); turn++) {
      expect(drawn(), isEmpty);
    }
    expect(drawn(), {-1});
    expect(draws.image(-1), isNotNull);
    draws.clear();
    expect(draws.image(-1), isNull);
  });

  test('a canvas waits with the canvases it shows and that show it', () {
    final draws = CanvasDraws(shown: (_) => null);
    var loaded = false;
    final ink = _ink((_) => loaded);
    const size = Size(4, 4);
    draws
      ..add(-1, size, _photo)
      ..add(-2, size, const [57, -1, 0, 0, 0, 0])
      ..add(-1, size, _fills(1))
      ..add(-3, size, _fills(1))
      ..add(-1, .zero, const []);
    expect(draws.flush(ink), {-3});
    expect(draws.image(-1), isNull);
    loaded = true;
    expect(draws.flush(ink), {-1, -2});
    expect(draws.image(-1), isNull);
    expect(draws.hiddenPixels, 32);
    draws.clear();
  });

  test('canvases out of sight are no more than shown ones may be', () {
    final draws = CanvasDraws(shown: (_) => null);
    for (var id = 1; id <= maxWatched + 1; id++) {
      draws.add(-id, const Size(1, 1), _fills(1));
    }
    expect(() => draws.flush(_ink()), throwsA(isA<AppRefused>()));
    draws.clear();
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

  testWidgets('a drawing that ends at the limit is told once per App start', (
    tester,
  ) async {
    final kit = CssKit(tester);
    const wall = {
      'display': 'block',
      'position': 'absolute',
      'left': 0,
      'top': 0,
      'width': 4000,
      'height': 4000,
      'background-color': '#ff336699',
    };
    final heavy = el('html', 0, 0, [
      _board(1),
      for (var id = 2; id < 600; id++) el('div', id, 2),
    ]);
    const styles = [_block, _block, wall];
    await kit.show(heavy, styles);
    expect(kit.reported, [boxesCut]);
    for (var turn = 1; turn < 4; turn++) {
      kit.answer(heavy, styles, state: _painted([(turn, 1, 400)]));
      await tester.pump();
      await tester.pump();
    }
    expect(kit.reported, [boxesCut, canvasCut]);
    kit.answer(heavy, styles, state: {'turn': null});
    await tester.pump();
    kit.answer(heavy, styles);
    await tester.pump();
    await tester.pump();
    expect(kit.reported, hasLength(3));
    expect(kit.reported.last, boxesCut);
  });

  testWidgets('a canvas that stays the same costs an answer nothing', (
    tester,
  ) async {
    final kit = CssKit(tester);
    final tree = el('html', 0, 0, [_board(1), _board(2)]);
    const styles = [_block, _block];
    await kit.show(tree, styles, state: _painted([(1, 1, 200)]));
    Object? image(int id) => kit.state.scene.root!.all
        .firstWhere((box) => box.id == id)
        .bitmap
        ?.image;
    final first = image(1);
    kit.answer(tree, styles, state: _painted([(1, 1, 200), (2, 2, 200)]));
    await tester.pump();
    await tester.pump();
    expect(image(1), same(first));
    expect(image(2), isNotNull);
    expect(kit.reported, isEmpty);
  });

  testWidgets('a box without finite size or place is left out', (tester) async {
    final kit = CssKit(tester);
    const card = {..._block, 'background-color': '#ff336699'};
    Map<String, Object?> turned(List<Object?> parts) => {
      ...card,
      'transform': parts,
    };
    const huge = ['scale', 1e300, 1e300, 1];
    final styles = [
      _block,
      card,
      turned([huge, huge]),
      turned([
        ['translate', double.maxFinite, 0, 0],
        huge,
      ]),
      turned([
        ['scale', 0, 0, 1],
      ]),
      turned([
        ['perspective', null],
      ]),
    ];
    final page = styles.length;
    styles.add({'display': 'block'});
    final tree = el('html', 0, page, [
      for (var style = 1; style < page; style++) el('div', style, style),
    ]);
    await kit.show(tree, styles);
    final scene = kit.state.scene;
    int? hit(double y) => scene.hit(Offset(5, y))?.id;
    expect([hit(20), hit(60), hit(100), hit(140), hit(180)], [1, 0, 0, 0, 5]);
    for (final box in scene.root!.all) {
      expect(kit.state.elements.place(box).isFinite, isTrue);
    }
    expect(tester.takeException(), isNull);
  });
}
