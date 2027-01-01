import 'package:flutter/foundation.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'css_conformance/live.dart';
import 'css_kit.dart';

const _face = 'main { font: 10px/1 Ahem; }';

extension on LiveApp {
  Offset at(String name, double across) =>
      rect(box(name)).topLeft + Offset(across, 5);

  Future<TestGesture> drag(Offset from, Offset to) async {
    final mouse = await tester.startGesture(from, kind: .mouse);
    await mouse.moveTo(to);
    await rest();
    return mouse;
  }

  Future<void> lead(LogicalKeyboardKey key) async {
    final mac = defaultTargetPlatform == .macOS;
    final LogicalKeyboardKey lead = mac ? .metaLeft : .controlLeft;
    await tester.sendKeyDownEvent(lead);
    await tester.sendKeyEvent(key);
    await tester.sendKeyUpEvent(lead);
    await rest();
  }
}

void main() {
  final apps = LiveApps()..start();
  final desktops = TargetPlatformVariant({.macOS, .linux});
  final calls = <String>[];

  Future<LiveApp> open(WidgetTester tester, String view, [String css = '']) {
    calls.clear();
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
      SystemChannels.platform,
      (call) async {
        if (call.method == 'Clipboard.setData') {
          calls.add((call.arguments as Map)['text'] as String);
        }
        return null;
      },
    );
    return apps.open(
      tester,
      'import { useRef, useState } from "liquid:app";\nimport "./styles.css";\n'
      'export default function View() {\n'
      'const field = useRef(null); const [said, say] = useState("");\n'
      'return <main>$view</main>; }',
      css: '$_face $css',
    );
  }

  String? copied() {
    final all = calls.toList();
    calls.clear();
    return all.isEmpty ? null : all.single;
  }

  testWidgets(
    'copy chart labels alone and with surrounding text',
    variant: desktops,
    (tester) async {
      final app = await open(
        tester,
        '<div className="a">Before</div>'
            '<svg className="chart" width="400" height="80" viewBox="0 0 200 40">'
            '<g transform="translate(5 0)"><text y="12">First <tspan className="pass">Second</tspan></text></g>'
            '<text y="26" className="skip">Skip</text>'
            '<text x="201" y="26">Clipped</text><text fill="none" y="26">Clear</text>'
            '<defs><path id="line" d="M5 36 H195"/></defs>'
            '<text><textPath href="#line">On path</textPath></text></svg>'
            '<div className="crop"><svg width="200" height="20"><text y="12">VisibleHidden</text></svg></div>'
            '<svg width="300" height="50"><defs><linearGradient id="shade"><stop stopColor="red"/></linearGradient>'
            '<clipPath id="cut"><rect width="30" height="50"/></clipPath></defs>'
            '<text y="10" fill="url(#shade)">Shaded</text><text y="10" fill="url(#none)">Unpainted</text>'
            '<g clipPath="url(#cut)"><text y="20">Partly</text><text x="60" y="20">Beyond</text></g>'
            '<text transform="translate(3 48) rotate(-90)">Axis</text>'
            '<text y="30"><tspan x="100">Line one</tspan><tspan x="100" dy="11">Line two</tspan></text></svg>'
            '<div className="b">After</div>',
        '.pass { pointer-events:none } .skip { user-select:none } .crop { width:70px; overflow:hidden }',
      );
      final first = app.rect(app.box('chart')).topLeft + const Offset(11, 16);
      final second = first.translate(160, 0);
      for (var i = 1; i <= 3; i++) {
        await tester.tapAt(second, kind: .mouse);
        if (i > 1) {
          await app.lead(.keyC);
          expect(copied()?.trim(), i == 2 ? 'Second' : 'First Second');
        }
      }
      await (await app.drag(
        first.translate(0, 48),
        first.translate(142, 48),
      )).up();
      await app.lead(.keyC);
      expect(copied(), 'On path');
      await (await app.drag(first, second)).up();
      await tester.sendKeyDownEvent(.shiftLeft);
      await app.tapAt(app.at('b', 60));
      await tester.sendKeyUpEvent(.shiftLeft);
      await app.lead(.keyC);
      expect(
        copied(),
        'First Second\nOn path\nVisibleHidden\nShaded\nPartly\nAxis\nLine one\nLine two\nAfter',
      );
      await (await app.drag(app.at('a', 1), app.at('b', 60))).up();
      await app.lead(.keyC);
      expect(
        copied(),
        'Before\nFirst Second\nOn path\nVisibleHidden\nShaded\nPartly\nAxis\nLine one\nLine two\nAfter',
      );
    },
  );

  testWidgets('a copy the system refuses is reported', (tester) async {
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
      SystemChannels.platform,
      (call) async => call.method == 'Clipboard.setData'
          ? throw PlatformException(code: 'busy', message: 'taken')
          : null,
    );
    final kit = CssKit(tester);
    await kit.show(el('p', 0, 0, ['Text']), [
      {'display': 'block', 'font-size': 10, 'line-height': 1},
    ]);
    kit.state.input.selection.focus.requestFocus();
    await tester.pump();
    await tester.sendKeyDownEvent(.metaLeft);
    await tester.sendKeyEvent(.keyA);
    await tester.sendKeyEvent(.keyC);
    await tester.sendKeyUpEvent(.metaLeft);
    await tester.pump();
    expect(kit.reported.single, contains('taken'));
  }, variant: TargetPlatformVariant.only(.macOS));

  testWidgets(
    'drag across controls without activating them',
    variant: desktops,
    (tester) async {
      final app = await open(
        tester,
        '<label className="a">First</label>'
            '<button className="b" onClick={() => say("pressed")}>Button</button>'
            '<a className="link" href="#end">Link</a>'
            '<div className="row" onClick={() => say("row")}>Second</div>'
            '<div className="s">{said}</div>',
        'label,button,a { display:block; font:inherit; padding:0; border:0 }',
      );
      for (final name in ['b', 'link', 'row']) {
        await (await app.drag(app.at(name, 1), app.at(name, 31))).up();
        await app.lead(.keyC);
        expect((copied(), app.text('s')), (name == 'row' ? 'Sec' : null, ''));
      }
      await (await app.drag(app.at('a', 1), app.at('row', 65))).up();
      await app.lead(.keyC);
      expect(copied(), 'First\nButton\nLink\nSecond');
      await app.press('b');
      expect(app.text('s'), 'pressed');
    },
  );

  testWidgets(
    'a short slip, Shift and App-owned drags keep their presses',
    variant: desktops,
    (tester) async {
      final app = await open(
        tester,
        '<p className="a">Text</p><label><input className="tick" type="checkbox" onChange={() => say("ticked")} />'
        '<span className="words">Tick this</span></label>'
        '<button className="b" onClick={() => say("pressed")}>Button</button>'
        '<div className="handle" onPointerDown={() => {}} onClick={() => say("handled")}>Handle</div>'
        '<div className="s">{said}</div>',
      );
      await (await app.drag(app.at('words', 11), app.at('words', 16))).up();
      await app.rest();
      expect(app.text('s'), 'ticked');
      await (await app.drag(app.at('a', 1), app.at('a', 31))).up();
      await tester.sendKeyDownEvent(.shiftLeft);
      await app.press('b');
      await tester.sendKeyUpEvent(.shiftLeft);
      expect(app.text('s'), 'pressed');
      final pen = await tester.startGesture(app.at('words', 1), kind: .stylus);
      await pen.moveTo(app.at('words', 80));
      await pen.up();
      await app.rest();
      expect(app.text('s'), 'pressed');
      await (await app.drag(app.at('handle', 1), app.at('handle', 41))).up();
      await app.rest();
      expect(app.text('s'), 'handled');
    },
  );

  testWidgets(
    'a held selection scrolls inside out until released',
    variant: desktops,
    (tester) async {
      final app = await open(
        tester,
        '<div className="outer"><div className="inner">'
            '<div className="start">Start</div><div style={{height:100}}>Middle</div>End'
            '</div><div style={{height:200}}>Tail</div></div>',
        '.outer,.inner { height:40px; overflow:auto }',
      );
      final mouse = await app.drag(
        app.at('start', 1),
        app.at('start', 85).translate(0, 65),
      );
      Future<void> step() => tester.pump(const Duration(milliseconds: 32));
      await step();
      expect(app.box('inner').scroll.dy, greaterThan(0));
      expect(app.box('outer').scroll.dy, 0);
      for (var i = 0; i < 8; i++) {
        await step();
      }
      await mouse.up();
      final scrolled = app.box('outer').scroll.dy;
      expect(scrolled, greaterThan(0));
      await step();
      expect(app.box('outer').scroll.dy, scrolled);
      await app.lead(.keyC);
      expect(copied(), contains('End'));
    },
  );

  testWidgets('read and copy fractions', variant: desktops, (tester) async {
    final app = await open(
      tester,
      '<math display="block"><mfrac><mn className="top">3</mn>'
          '<mn className="bottom">8</mn></mfrac><mo>=</mo><mfrac aria-label="six sixteenths"><mn>6</mn><mn>16</mn></mfrac></math>',
      'math { font:44px/1 Ahem; }',
    );
    final top = app.rect(app.box('top'));
    final bottom = app.rect(app.box('bottom'));
    expect(top.bottom, closeTo(bottom.top, 1));
    expect(top.center.dx, closeTo(bottom.center.dx, 1));
    expect(app.box('top').border.bottom, greaterThan(1));
    await tester.tapAt(top.center, kind: .mouse);
    await app.rest();
    await app.lead(.keyA);
    await app.lead(.keyC);
    expect(copied(), '3/8\n=\n6/16');
    expect(find.bySemanticsLabel('six sixteenths'), findsOneWidget);
    expect(find.bySemanticsLabel('3/8'), findsOneWidget);
  });

  testWidgets(
    'text is selected across elements by mouse, keys and touch and '
    'copied only on command',
    variant: desktops,
    (tester) async {
      final app = await open(
        tester,
        '<p className="a">One <b>two</b></p><p className="b">Three</p>',
      );
      Future<void> check(String? text) async {
        expect(copied(), isNull);
        await app.lead(.keyC);
        expect(copied(), text);
      }

      final mouse = await app.drag(app.at('a', 200), app.at('b', 30));
      await mouse.up();
      await check('\nThr');
      await (await app.drag(app.at('a', 1), app.at('b', 200))).up();
      await check('One two\nThree');
      await tester.sendKeyDownEvent(.shiftLeft);
      await tester.tapAt(app.at('a', 31), kind: .mouse);
      await check('One');
      await tester.sendKeyEvent(.arrowLeft);
      await tester.sendKeyUpEvent(.shiftLeft);
      await check('On');
      for (var i = 0; i < 2; i++) {
        await tester.tapAt(app.at('a', 55), kind: .mouse);
      }
      await check('two');
      await tester.tapAt(
        app.at('a', 55),
        kind: .mouse,
        buttons: kSecondaryButton,
      );
      await tester.pumpAndSettle();
      await tester.tap(find.text('Copy'));
      expect(copied(), 'two');
      final finger = await tester.startGesture(app.at('a', 15));
      await tester.pump(kLongPressTimeout);
      await finger.moveTo(app.at('b', 65));
      await finger.up();
      await tester.pumpAndSettle();
      expect(copied(), isNull);
      await tester.tap(find.text('Copy'));
      expect(copied(), 'One two\nThree');
      await app.lead(.escape);
      await check(null);
    },
  );

  testWidgets(
    'a copy holds only what shows as selected or can be scrolled to',
    variant: desktops,
    (tester) async {
      final app = await open(
        tester,
        '<p className="a">Seen</p><p className="none">No<b className="text">Yes</b></p>'
            '<p>x<i className="clear">Clear</i><i className="nil">Nil</i><i className="off">Off</i></p>'
            '<p className="faint">Faint</p><p className="clip">Clip</p><p className="gone">Gone</p>'
            '<button>Go</button><input defaultValue="Field" />'
            '<table><tbody><tr><td>a</td><td /><td>b</td></tr><tr><td>c</td></tr></tbody></table>'
            '<div className="list"><p>1</p><p>2</p><p>3</p></div>',
        '.none { user-select: none; } .text { user-select: text; } .clear { color: transparent; } '
            '.nil { font-size: 0; } .off { position: absolute; left: -9999px; } .faint { opacity: 0; } '
            '.clip { position: absolute; width: 1px; height: 1px; overflow: hidden; } '
            '.gone { visibility: hidden; } .list { height: 10px; overflow: auto; }',
      );
      await app.tapAt(app.at('a', 5));
      await app.lead(.keyA);
      expect(copied(), isNull);
      await app.lead(.keyC);
      expect(copied(), 'Seen\nYes\nx\nGo\na\t\tb\nc\n1\n2\n3');
    },
  );

  testWidgets(
    'a redraw keeps the selection until its own text changes',
    variant: desktops,
    (tester) async {
      final app = await open(
        tester,
        '<p>{said}</p><p className="a">{said === "stop" ? "Other" : "One two"}</p>'
            '<p className="b" onPointerEnter={() => say("longer")}>b</p>'
            '<p className="c" onPointerEnter={() => say("stop")}>c</p>',
        'p:hover, p:active { color: red; }',
      );
      final mouse = await app.drag(app.at('a', 1), app.at('a', 31));
      await mouse.up();
      for (final (over, text) in [('b', 'One'), ('c', null)]) {
        await mouse.moveTo(app.at(over, 5));
        await app.rest();
        await app.lead(.keyC);
        expect(copied(), text, reason: over);
      }
    },
  );

  testWidgets(
    'clicks, drags, keys and focus of the App stay its own',
    variant: desktops,
    (tester) async {
      final app = await open(
        tester,
        '<p className="a" onClick={() => field.current.focus()}>One two</p>'
        '<input className="f" ref={field} />'
        '<div className="g" tabIndex={0} onKeyDown={(event) => say(event.key)}><p className="b">Game</p></div>'
        '<p className="c" onPointerMove={() => say("moved")}>Drag me</p><p className="s">{said}</p>',
      );
      String focused() => 'fg'
          .split('')
          .where((name) => app.page.input.focusOf(app.box(name)).hasFocus)
          .join();
      await (await app.drag(app.at('a', 1), app.at('a', 8))).up();
      await app.rest();
      expect(focused(), 'f');
      await app.tapAt(app.at('b', 5));
      expect(focused(), 'g');
      await app.keys([LogicalKeyboardKey.arrowRight]);
      expect(app.text('s'), 'ArrowRight');
      await (await app.drag(app.at('c', 1), app.at('c', 40))).up();
      await app.lead(.keyC);
      expect((app.text('s'), copied()), ('moved', null));
    },
  );
}
