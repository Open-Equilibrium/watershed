import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/theme/tokens.g.dart';

import 'core_kit.dart';

void main() {
  final kit = CoreKit();

  testWidgets('the sidebar toggle and ⌃⌘S hide and show the sidebar while '
      'the toggle keeps its place', (tester) async {
    await kit.show(tester, const [TextPart('Hello')]);
    final card = find.byKey(const Key('content card'));
    final shown = tester.getRect(card).left;
    final toggle = tester.getRect(find.byTooltip('Hide sidebar'));
    expect(find.text('Tables'), findsOneWidget);

    await tester.tap(find.byTooltip('Hide sidebar'));
    await tester.pumpAndSettle();
    expect(find.text('Tables'), findsNothing);
    expect(tester.getRect(find.byTooltip('Show sidebar')), toggle);
    expect(tester.getRect(card).left, shown - WsMetrics.widthSide);

    FocusManager.instance.primaryFocus?.unfocus();
    await tester.sendKeyDownEvent(.controlLeft);
    await tester.sendKeyDownEvent(.metaLeft);
    await tester.sendKeyEvent(.keyS);
    await tester.sendKeyUpEvent(.metaLeft);
    await tester.sendKeyUpEvent(.controlLeft);
    await tester.pumpAndSettle();
    expect(find.text('Tables'), findsOneWidget);
    expect(tester.getRect(find.byTooltip('Hide sidebar')), toggle);
  });

  testWidgets('the entry in the top row opens the Command Center and shows '
      'its key', (tester) async {
    await kit.show(tester, const [TextPart('Hello')]);
    final entry = find.bySemanticsLabel('Search, run or ask');
    expect(
      tester.getRect(entry),
      const Rect.fromLTWH(
        76,
        WsMetrics.space3,
        WsMetrics.widthCommandEntry,
        WsMetrics.heightCommandEntry,
      ),
    );
    expect(
      find.descendant(
        of: find.byKey(const Key('command center entry')),
        matching: find.text('⌘K'),
      ),
      findsOneWidget,
    );
    expect(find.text('Search or run a command'), findsNothing);

    await tester.tap(entry);
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('command center')), findsOneWidget);
  });
}
