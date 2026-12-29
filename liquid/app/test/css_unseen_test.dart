import 'package:flutter/gestures.dart';
import 'package:flutter_test/flutter_test.dart';

import 'css_conformance/live.dart';
import 'css_restyle.dart';

String _keys(String name, String shown, String hidden) =>
    ' @keyframes $name { 0%, 30% { $shown; } 31%, 70% { $hidden; } 71%, 100% { $shown; } }';

final _css =
    '$restyleCss .in { height: 400px; } .port { height: 100px; overflow: auto; }'
    ' .stuck { position: sticky; top: 0; } .seen { visibility: visible; }'
    ' .line { width: 60px; } .timed { animation-duration: 1s; animation-timing-function: linear; animation-iteration-count: infinite; }'
    ' .along { animation-timing-function: linear; animation-fill-mode: both; animation-timeline: scroll(nearest); }'
    ' .vis { animation-name: vis; } .dis { animation-name: dis; }'
    '${_keys('vis', 'visibility: visible', 'visibility: hidden')}'
    '${_keys('dis', 'display: block', 'display: none')}';

const _other = '<input className="other" />';

String _port(String inside, [String more = '']) =>
    '<main className="page"><div className="port"><div className="in $more">'
    '$inside</div></div>$_other</main>';

void main() {
  final apps = LiveApps()..start();

  for (final (name, view, kept) in const [
    (
      'field whose visibility goes',
      '<input className="line timed vis" />',
      false,
    ),
    (
      'field in a box whose visibility goes',
      '<div className="timed vis"><input className="line" /></div>',
      false,
    ),
    (
      'visible field in a box whose visibility goes',
      '<div className="timed vis"><input className="line seen" /></div>',
      true,
    ),
    (
      'visible field in a box that is not displayed',
      '<div className="timed dis"><input className="line seen" /></div>',
      false,
    ),
    (
      'field that is not displayed',
      '<input className="line timed dis" />',
      false,
    ),
    (
      'field in words that are not displayed',
      '<span className="timed dis"><input className="line" /></span>',
      false,
    ),
    (
      'button in a box whose visibility goes',
      '<div className="timed vis"><button className="line">x</button></div>',
      false,
    ),
    (
      'button in a box that is not displayed',
      '<div className="timed dis"><button className="line">x</button></div>',
      false,
    ),
  ]) {
    testWidgets('a $name ${kept ? 'keeps' : 'loses'} the focus', (
      tester,
    ) async {
      final app = await apps.open(
        tester,
        '<main className="page">$view$_other</main>',
        css: _css,
      );
      final scene = sceneOf(tester);
      final input = inputOf(tester);
      final start = scene.now;
      Future<void> at(double time) async {
        scene.step(start + time);
        await tester.pump();
        await tester.pump();
      }

      bool on() => input.focusOf(app.box('line')).hasPrimaryFocus;
      Future<bool> takes(Future<void> Function() act) async {
        input.focusOf(app.box('other')).requestFocus();
        await tester.pump();
        await act();
        await tester.pump();
        return on();
      }

      Future<void> focus() async => input.focus(app.box('line'));
      await at(0.2);
      final place = app.rect(app.box('line')).center;
      bool hit() => scene.hit(place)?.within(app.box('line')) ?? false;
      expect((await takes(focus), hit()), (true, true));
      await at(0.5);
      expect((on(), hit()), (kept, kept));
      expect(await takes(focus), kept);
      final tabbed = await takes(() async {
        await tester.sendKeyDownEvent(.shiftLeft);
        await tester.sendKeyEvent(.tab);
        await tester.sendKeyUpEvent(.shiftLeft);
      });
      expect(tabbed, kept);
      await at(0.8);
      expect((on(), await takes(focus)), (kept, true));
    });
  }

  testWidgets('a button hidden by a wheel loses the focus', (tester) async {
    final app = await apps.open(
      tester,
      _port(
        '<div className="stuck"><button className="line along vis">x</button></div>',
      ),
      css: _css,
    );
    final input = inputOf(tester);
    input.focusOf(app.box('line')).requestFocus();
    await tester.pump();
    await tester.pump();
    await tester.sendEventToBinding(
      PointerScrollEvent(
        position: app.rect(app.box('port')).topLeft + const Offset(20, 60),
        scrollDelta: const Offset(0, 150),
      ),
    );
    await tester.pump();
    await tester.pump();
    expect(app.box('port').scroll.dy, 150);
    expect(app.box('line').style.visible, isFalse);
    expect(input.focusOf(app.box('line')).hasPrimaryFocus, isFalse);
    expect(tester.takeException(), isNull);
  });

  testWidgets('a button hidden while its page is laid out loses the focus', (
    tester,
  ) async {
    final app = await apps.open(
      tester,
      _port(
        '<div className="stuck"><button className="line along vis">x</button></div>',
      ),
      css: '$_css .in { height: 1000px; } .page:hover .in { height: 320px; }',
    );
    final input = inputOf(tester);
    input.scrolls.to(app.box('port'), null, 100, smooth: false);
    await app.rest();
    input.focusOf(app.box('line')).requestFocus();
    await tester.pump();
    expect(input.focusOf(app.box('line')).hasPrimaryFocus, isTrue);
    final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
    addTearDown(mouse.removePointer);
    await mouse.addPointer(location: const Offset(599, 599));
    await mouse.moveTo(app.rect(app.box('other')).center);
    await app.rest();
    await tester.pump();
    await tester.pump();
    expect(app.box('port').scroll.dy, 100);
    expect(app.box('line').style.visible, isFalse);
    expect(input.focusOf(app.box('line')).hasPrimaryFocus, isFalse);
    expect(tester.takeException(), isNull);
  });

  testWidgets('a field hidden from its first layout takes no focus', (
    tester,
  ) async {
    final app = await apps.open(
      tester,
      _port('<div className="stuck"><input className="line first" /></div>'),
      css:
          '$_css @keyframes early { 0%, 30% { visibility: hidden; } 31%, 100% { visibility: visible; } }'
          ' .first { animation: early linear both; animation-timeline: scroll(nearest); }',
    );
    final input = inputOf(tester);
    await tester.pump();
    expect(app.box('line').style.visible, isFalse);
    input.focusOf(app.box('line')).requestFocus();
    await tester.pump();
    expect(input.focusOf(app.box('line')).hasPrimaryFocus, isFalse);
  });
}
