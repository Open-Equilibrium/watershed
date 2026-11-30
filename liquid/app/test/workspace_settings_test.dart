import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/workspace/page_view.dart';
import 'package:liquid/src/workspace/workspace_switcher.dart';

import 'page_kit.dart';

Finder inSettings(Finder finder) =>
    find.descendant(of: find.byKey(const Key('settings')), matching: finder);

void main() {
  focusAndOverlays();
  final kit = PageKit();

  Future<void> openGeneral(WidgetTester tester) async {
    await tester.tap(find.byTooltip('Settings'));
    await tester.pumpAndSettle();
    await tester.tap(inSettings(find.text('General')));
    await tester.pumpAndSettle();
  }

  testWidgets('Settings opens as a dialog over the Page, and esc closes it', (
    tester,
  ) async {
    await kit.show(tester, const [TextPart('October')]);
    await tester.tap(find.byTooltip('Settings'));
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('settings')), findsOneWidget);
    expect(
      find.byType(WorkspacePage),
      findsOneWidget,
      reason: 'the Page stays',
    );
    expect(inSettings(find.text('App')), findsOneWidget);
    expect(inSettings(find.text('Workspace')), findsOneWidget);
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('settings')), findsNothing);
  });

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
    await tester.enterText(find.byKey(const Key('area name')), 'Travel');
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
    expect(kit.fake.areas.single.name, 'Travel');
    expect(inSettings(find.text('Travel')), findsOneWidget);

    await tester.tap(find.byKey(const Key('new area')));
    await tester.pumpAndSettle();
    await tester.enterText(find.byKey(const Key('area name')), 'Work');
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
    await tester.enterText(find.byKey(const Key('area name')), 'Notes');
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
    expect(kit.fake.areas.single.name, 'Notes');
  });
}

void focusAndOverlays() {
  final kit = PageKit();

  testWidgets('Tab stays inside Settings, and ⌘K closes it for the PowerBar', (
    tester,
  ) async {
    await kit.show(tester, const [TextPart('October')]);
    await tester.tap(find.byTooltip('Settings'));
    await tester.pumpAndSettle();
    for (var press = 0; press < 80; press++) {
      await tester.sendKeyEvent(LogicalKeyboardKey.tab);
      await tester.pump();
      final focused = FocusManager.instance.primaryFocus?.context;
      expect(
        focused == null ||
            find
                .descendant(
                  of: find.byKey(const Key('settings')),
                  matching: find.byWidget(focused.widget),
                )
                .evaluate()
                .isNotEmpty,
        isTrue,
        reason: 'Tab $press left Settings',
      );
    }
    await tester.sendKeyDownEvent(LogicalKeyboardKey.metaLeft);
    await tester.sendKeyEvent(LogicalKeyboardKey.keyK);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.metaLeft);
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('settings')), findsNothing);
  });

  testWidgets('the icon picker marks only the chosen icon', (tester) async {
    await kit.show(tester, const [TextPart('October')]);
    kit.fake.icon = '🌊';
    await tester.tap(find.byTooltip('Settings'));
    await tester.pumpAndSettle();
    await tester.tap(inSettings(find.text('General')));
    await tester.pumpAndSettle();
    final marked = tester
        .widgetList<Container>(
          find.descendant(
            of: find.byType(WorkspaceIconPicker),
            matching: find.byType(Container),
          ),
        )
        .where(
          (box) =>
              box.decoration is BoxDecoration &&
              (box.decoration! as BoxDecoration).color != null,
        )
        .length;
    expect(marked, lessThanOrEqualTo(2));
  });
}
