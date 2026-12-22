import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'focus_kit.dart';
import 'page_kit.dart';

Finder inSettings(Finder finder) =>
    inside(find.byKey(const Key('settings')), finder);

void main() {
  final kit = PageKit();

  Future<void> openGeneral(WidgetTester tester) async {
    await tap(tester, find.byTooltip('Settings'));
    await tap(tester, inSettings(find.text('General')));
  }

  testWidgets('General renames the Workspace and its areas', (tester) async {
    await kit.show(tester, const [TextPart('October')]);
    await openGeneral(tester);
    expectOne(inSettings(find.text('1 Page, 0 Sources')));

    await tester.enterText(
      find.byKey(const Key('settings workspace name')),
      'Home',
    );
    await tester.testTextInput.receiveAction(TextInputAction.done);
    await tester.pumpAndSettle();
    expect(kit.fake.name, 'Home');

    final area = kit.fake.areas.single;
    await tap(tester, find.byKey(Key('area menu ${area.id}')));
    await tap(tester, find.byKey(Key('rename ${area.id}')));
    await tester.enterText(find.byKey(const Key('rename name')), 'Travel');
    await key(tester, LogicalKeyboardKey.enter);
    expect(kit.fake.areas.single.name, 'Travel');
    expectOne(inSettings(find.text('Travel')));

    await tap(tester, find.byKey(const Key('new area')));
    await tester.enterText(find.byKey(const Key('rename name')), 'Work');
    await key(tester, LogicalKeyboardKey.enter);
    expect([for (final area in kit.fake.areas) area.name], ['Travel', 'Work']);
  });

  testWidgets('an area’s menu in the Explorer renames it too', (tester) async {
    await kit.show(tester, const [TextPart('October')]);
    await areaMenu(tester);
    await tap(tester, find.byKey(const Key('rename area')));
    await tester.enterText(find.byKey(const Key('area name')), 'Notes');
    await tester.testTextInput.receiveAction(TextInputAction.done);
    await tester.pumpAndSettle();
    expect(kit.fake.areas.single.name, 'Notes');
  });
}
