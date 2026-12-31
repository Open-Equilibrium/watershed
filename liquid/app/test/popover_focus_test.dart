import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/menu.dart';
import 'package:liquid/src/workspace/cell_pickers.dart';
import 'package:liquid/src/workspace/choice_anchor.dart';

import 'css_conformance/live.dart';

void main() {
  final apps = LiveApps()..start();
  final mac = TargetPlatformVariant.only(.macOS);
  const css = '.a, .b { display: block; } .b { margin-top: 420px; }';

  testWidgets(
    'a click from the picker of one date into another date never '
    'changes the first',
    variant: mac,
    (tester) async {
      final app = await apps.open(
        tester,
        '<div><input className="a" type="date" defaultValue="2024-02-10" /><input className="b" type="date" defaultValue="2024-02-10" /></div>',
        css: css,
      );
      await app.tap(app.parts('a', '-webkit-calendar-picker-indicator').first);
      expect(find.byType(DatePicker), findsOneWidget);
      await app.tap(app.parts('b', '-webkit-datetime-edit-month-field').first);
      expect(find.byType(DatePicker), findsNothing);
      await app.keys(['3']);
      expect(app.value('a'), '2024-02-10');
    },
  );

  Widget panel() => const FloatingPanel(
    child: Focus(child: SizedBox(width: 80, height: 40, child: Text('Inside'))),
  );
  Widget button(VoidCallback? open) =>
      GhostButton(label: 'Filter', focusable: true, onPressed: open!);

  for (final (name, popover) in [
    (
      'popover',
      QueryAnchor(anchor: (toggle, _) => button(toggle), menu: (_) => panel()),
    ),
    (
      'menu',
      MenuButton<void>(
        trigger: button,
        panel: (height: 40, build: (_) => panel()),
      ),
    ),
  ]) {
    testWidgets(
      'a click from an open $name into a date of an App types there, '
      'and Escape gives the focus back to its button',
      variant: mac,
      (tester) async {
        final app = await apps.open(
          tester,
          '<div><input className="b" type="date" defaultValue="2024-02-10" /></div>',
          css: css,
          around: (app) => Stack(
            children: [
              app,
              Material(child: popover),
            ],
          ),
        );
        final filter = find.text('Filter');
        final own = Focus.of(tester.element(filter))..requestFocus();
        await app.rest();
        await tester.tap(filter);
        await app.rest();
        expect(find.text('Inside'), findsOneWidget);
        Focus.of(tester.element(find.text('Inside'))).requestFocus();
        await app.rest();
        await tester.sendKeyEvent(.escape);
        await app.rest();
        expect(find.text('Inside'), findsNothing);
        expect(FocusManager.instance.primaryFocus, own);
        await tester.tap(filter);
        await app.rest();
        await app.tap(
          app.parts('b', '-webkit-datetime-edit-month-field').first,
        );
        expect(find.text('Inside'), findsNothing);
        await app.keys(['3']);
        expect(app.value('b'), '2024-03-10');
      },
    );
  }
}
