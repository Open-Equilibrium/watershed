import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'core_kit.dart';
import 'focus_kit.dart';

void main() {
  final kit = CoreKit();

  testWidgets('the sidebar toggle and ⌃⌘S hide and show the sidebar', (
    tester,
  ) async {
    await kit.show(tester, const [TextPart('Hello')]);
    expect(find.text('Tables'), findsOneWidget);

    await tester.tap(find.byTooltip('Hide sidebar'));
    await tester.pumpAndSettle();
    expect(find.text('Tables'), findsNothing);
    expectOne(find.byTooltip('Show sidebar'));

    FocusManager.instance.primaryFocus?.unfocus();
    await tester.sendKeyDownEvent(.controlLeft);
    await tester.sendKeyDownEvent(.metaLeft);
    await tester.sendKeyEvent(.keyS);
    await tester.sendKeyUpEvent(.metaLeft);
    await tester.sendKeyUpEvent(.controlLeft);
    await tester.pumpAndSettle();
    expect(find.text('Tables'), findsOneWidget);
    expectOne(find.byTooltip('Hide sidebar'));
  });

  testWidgets('the entry in the top row opens the Command Center and shows '
      'its key', (tester) async {
    await kit.show(tester, const [TextPart('Hello')]);
    final entry = find.bySemanticsLabel('Search, run or ask');
    expectOne(inside(keyed('command center entry'), find.text('⌘K')));
    expectNone(find.byKey(const Key('command center')));

    await tester.tap(entry);
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('command center')), findsOneWidget);
  });
}
