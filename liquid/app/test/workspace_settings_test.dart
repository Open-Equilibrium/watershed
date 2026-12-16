import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'page_kit.dart';

Finder inSettings(Finder finder) =>
    find.descendant(of: find.byKey(const Key('settings')), matching: finder);

void main() {
  final kit = PageKit();

  Future<void> openGeneral(WidgetTester tester) async {
    await tester.tap(find.byTooltip('Settings'));
    await tester.pumpAndSettle();
    await tester.tap(inSettings(find.text('General')));
    await tester.pumpAndSettle();
  }

  testWidgets('General renames the Workspace and its areas', (tester) async {
    await kit.show(tester, const [TextPart('October')]);
    await openGeneral(tester);
    expect(inSettings(find.text('1 Page, 0 Sources')), findsOneWidget);

    await tester.enterText(
      find.byKey(const Key('settings workspace name')),
      'Home',
    );
    await tester.testTextInput.receiveAction(TextInputAction.done);
    await tester.pumpAndSettle();
    expect(kit.fake.name, 'Home');

    final area = kit.fake.areas.single;
    await tester.tap(find.byKey(Key('area menu ${area.id}')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(Key('rename ${area.id}')));
    await tester.pumpAndSettle();
    await tester.enterText(find.byKey(const Key('rename name')), 'Travel');
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
    expect(kit.fake.areas.single.name, 'Travel');
    expect(inSettings(find.text('Travel')), findsOneWidget);

    await tester.tap(find.byKey(const Key('new area')));
    await tester.pumpAndSettle();
    await tester.enterText(find.byKey(const Key('rename name')), 'Work');
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
    expect([for (final area in kit.fake.areas) area.name], ['Travel', 'Work']);
  });

  testWidgets('an area’s menu in the Explorer renames it too', (tester) async {
    await kit.show(tester, const [TextPart('October')]);
    await tester.tap(find.byTooltip('New Page or Source').first);
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const Key('rename area')));
    await tester.pumpAndSettle();
    await tester.enterText(find.byKey(const Key('rename name')), 'Notes');
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
    expect(kit.fake.areas.single.name, 'Notes');
  });
}
