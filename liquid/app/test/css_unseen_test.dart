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
}
