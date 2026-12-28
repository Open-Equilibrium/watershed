import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/menu.dart';
import 'package:liquid/src/workspace/cell_pickers.dart';
import 'package:liquid/src/workspace/css/css_view.dart';

import 'css_conformance/live.dart';

const _view =
    '<main><div className="all" onContextMenu={(e) => { if (e.target.id !== "free") e.preventDefault(); say([e.target.id, e.button, e.buttons, e.ctrlKey, e.clientX, e.type].join()); }}>'
    '<button id="b" className="b" onClick={() => say("click")}>x</button>'
    '<input id="kept" className="kept" defaultValue="word" /><input id="free" className="free" defaultValue="word" />'
    '<p className="c">{said}</p></div><button className="out" onClick={() => say("out")}>x</button></main>';
const _css =
    '.page, body { margin: 0; } button, input { display: block; margin: 0; width: 100px; height: 40px; }';

void main() {
  final apps = LiveApps()..start();
  const mac = TargetPlatformVariant(<TargetPlatform>{.macOS});

  testWidgets('a second press asks the App for its own menu', variant: mac, (
    tester,
  ) async {
    final app = await apps.open(tester, _view, css: _css);
    final at = app.rect(app.box('b')).center;
    await tester.tapAt(at, buttons: kSecondaryButton, kind: .mouse);
    await app.rest();
    expect(app.text('c'), 'b,2,2,false,50,contextmenu');
    await tester.sendKeyDownEvent(.controlLeft);
    await app.press('b');
    expect(app.text('c'), 'b,0,1,true,50,contextmenu');
    await tester.sendKeyUpEvent(.controlLeft);
    await app.press('b');
    expect(app.text('c'), 'click');
    app.page.input.focusOf(app.box('b')).requestFocus();
    await app.keys([LogicalKeyboardKey.contextMenu]);
    expect(app.text('c'), 'b,-1,0,false,50,contextmenu');
  });

  testWidgets('the menu key asks at the element that has the keyboard', (
    tester,
  ) async {
    const view =
        '<main onContextMenu={(e) => { e.preventDefault(); say(e.target.id); }}>{said && <button key="new" id="new">new</button>}'
        '<button id="last">x</button><input id="first" tabIndex={1} /><button id="never" tabIndex={-1}>x</button>'
        '<input id="next" /><input id="off" disabled /><p className="c">{said}</p></main>';
    final app = await apps.open(tester, view, css: _css);
    Future<void> asks(String id) async {
      await app.keys([LogicalKeyboardKey.contextMenu]);
      expect(app.text('c'), id);
    }

    Future<void> focus(String id) async {
      final all = tester
          .state<CssViewState>(find.byType(CssOpening))
          .scene
          .root!
          .all;
      final box = all.firstWhere((box) => box.props['id'] == id);
      app.page.input.focusOf(box).requestFocus();
      await tester.pump();
    }

    await focus('last');
    await asks('last');
    await app.keys([LogicalKeyboardKey.tab]);
    await asks('next');
    await focus('never');
    await asks('never');
    await app.keys([LogicalKeyboardKey.tab]);
    await asks('next');
    for (final id in ['last', 'new', 'first']) {
      await tester.sendKeyDownEvent(.shiftLeft);
      await app.keys([LogicalKeyboardKey.tab]);
      await tester.sendKeyUpEvent(.shiftLeft);
      await asks(id);
    }
  });

  testWidgets('a long touch asks for the menu and presses nothing', (
    tester,
  ) async {
    final app = await apps.open(tester, _view, css: _css);
    final at = app.rect(app.box('b')).center;
    final finger = await tester.startGesture(at);
    await tester.pump(kLongPressTimeout);
    await app.rest();
    expect(app.text('c'), 'b,0,1,false,50,contextmenu');
    await finger.up();
    await app.rest();
    expect(app.text('c'), 'b,0,1,false,50,contextmenu');
    final moved = await tester.startGesture(app.rect(app.box('out')).center);
    await tester.pump(kLongPressTimeout);
    await moved.up();
    await app.rest();
    expect(app.text('c'), 'out');
  });

  const quiet =
      '<main><div className="all" onContextMenu={(e) => { e.preventDefault(); say("menu"); }}>'
      '<select className="s" onChange={(e) => say(e.target.value)}><option>one</option><option>two</option></select>'
      '<input className="r" type="range" onChange={(e) => say(e.target.value)} />'
      '<input className="n" type="number" defaultValue="5" onChange={(e) => say(e.target.value)} />'
      '<input className="d" type="date" defaultValue="2026-12-24" />'
      '<input className="k" type="color" /><details className="t"><summary className="y">x</summary><p>x</p></details>'
      '<select className="l" size={2} onChange={(e) => say(e.target.value)}><option className="o">one</option><option className="p">two</option></select>'
      '<textarea className="area" /></div><p className="c">{said}</p></main>';

  testWidgets(
    'a press that asked for the menu works no control',
    variant: mac,
    (tester) async {
      final app = await apps.open(tester, quiet, css: _css);
      Offset right(String name) =>
          app.rect(app.box(name)).centerRight - const Offset(6, 4);
      final places = {
        's': app.rect(app.box('s')).center,
        'r': right('r'),
        'n': right('n'),
        'd': right('d'),
        'k': app.rect(app.box('k')).center,
        'y': app.rect(app.box('y')).centerLeft + const Offset(4, 0),
        'p': app.rect(app.box('p')).center,
      };
      Future<void> unmoved(String name) async {
        await app.rest();
        await tester.pumpAndSettle();
        expect(app.text('c'), 'menu', reason: name);
        expect(find.byType(Menu), findsNothing, reason: name);
        expect(find.byType(DatePicker), findsNothing, reason: name);
        expect(find.byType(TextField), findsNWidgets(2), reason: name);
        expect(app.prop('t', 'open'), isNot(true), reason: name);
        expect(app.value('n'), '5', reason: name);
      }

      for (final MapEntry(key: name, value: at) in places.entries) {
        final finger = await tester.startGesture(at);
        for (var i = 0; i < 12; i++) {
          await tester.pump(kLongPressTimeout ~/ 5);
        }
        await app.rest();
        await finger.up();
        await unmoved('$name held');
        await tester.sendKeyDownEvent(.controlLeft);
        await tester.tapAt(at, kind: .mouse);
        await tester.sendKeyUpEvent(.controlLeft);
        await unmoved('$name with control');
      }
      await tester.longPressAt(places['r']!);
      await app.rest();
      app.page.input.focusOf(app.box('r')).requestFocus();
      await app.keys([LogicalKeyboardKey.arrowRight]);
      expect(app.text('c'), '51');
      for (final (name, told) in [('r', '100'), ('p', 'two'), ('n', '6')]) {
        await tester.tapAt(places[name]!);
        await app.rest();
        expect(app.text('c'), told, reason: name);
      }
      await tester.tapAt(places['s']!);
      await tester.pumpAndSettle();
      expect(find.byType(Menu), findsOneWidget);
    },
  );

  testWidgets('a finger that moves asks for no menu', (tester) async {
    final app = await apps.open(tester, quiet, css: _css);
    for (final (name, at) in [
      ('area', app.rect(app.box('area')).bottomRight - const Offset(4, 4)),
      ('r', app.rect(app.box('r')).center),
    ]) {
      final finger = await tester.startGesture(at);
      for (var i = 0; i < 8; i++) {
        await finger.moveBy(const Offset(4, 0));
        await tester.pump(kLongPressTimeout ~/ 5);
      }
      await finger.up();
      await app.rest();
      expect(app.text('c'), isNot('menu'), reason: name);
    }
  });

  testWidgets(
    'the menu of a field opens unless the App keeps it',
    variant: mac,
    (tester) async {
      tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
        SystemChannels.platform,
        (call) async =>
            call.method == 'Clipboard.hasStrings' ? {'value': true} : null,
      );
      final app = await apps.open(tester, _view, css: _css);
      for (final (name, menus) in [('kept', 0), ('free', 1)]) {
        await tester.tapAt(
          app.rect(app.box(name)).center,
          buttons: kSecondaryButton,
          kind: .mouse,
        );
        await app.rest();
        await tester.pump();
        expect(app.text('c'), startsWith('$name,2'));
        expect(find.text('Paste'), findsNWidgets(menus), reason: name);
        final editor = tester
            .stateList<EditableTextState>(find.byType(EditableText))
            .elementAt(menus);
        expect(editor.selectionOverlay?.toolbarIsVisible ?? false, menus == 1);
        if (menus == 1) continue;
        await tester.tapAt(
          app.rect(app.box('out')).center,
          buttons: kSecondaryButton,
          kind: .mouse,
        );
        await tester.pump();
        expect(find.text('Paste'), findsNothing);
      }
    },
  );

  testWidgets(
    'an answer decides only the menu of its own press',
    variant: mac,
    (tester) async {
      tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
        SystemChannels.platform,
        (call) async =>
            call.method == 'Clipboard.hasStrings' ? {'value': true} : null,
      );
      final app = await apps.open(
        tester,
        _view.replaceFirst(
          '</div><button',
          '</div><input className="own" defaultValue="word" /><button',
        ),
        css: _css,
      );
      Future<void> second(String name) => tester.tapAt(
        app.rect(app.box(name)).center,
        buttons: kSecondaryButton,
        kind: .mouse,
      );
      await second('kept');
      await second('own');
      await app.rest();
      await tester.pumpAndSettle();
      expect(find.text('Paste'), findsOneWidget);
      await second('free');
      await second('kept');
      await app.rest();
      await tester.pumpAndSettle();
      expect(find.text('Paste'), findsNothing);
    },
  );
}
