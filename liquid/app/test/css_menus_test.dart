import 'package:flutter/gestures.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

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
      }
    },
  );
}
