import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/workspace/markdown_view.dart';

import 'fake_backend.dart';
import 'focus_kit.dart';

void main() {
  late List<String> cited;

  setUp(() {
    ChatMarkdown.read = (text) => plainMarkdown(text, true);
  });

  Future<void> show(WidgetTester tester, String text) async {
    cited = [];
    await pumpApp(
      tester,
      Scaffold(
        body: SingleChildScrollView(
          child: MarkdownView(text: text, chat: true, onCite: cited.add),
        ),
      ),
    );
  }

  Future<void> selectAll(WidgetTester tester) async {
    await tester.tapAt(
      tester.getTopLeft(find.byType(RichText).first) + const Offset(2, 2),
    );
    await tester.pump();
    tester
        .state<SelectableRegionState>(find.byType(SelectableRegion))
        .selectAll(SelectionChangedCause.keyboard);
    await tester.pumpAndSettle();
  }

  Finder cite() => find.widgetWithText(GhostButton, 'Cite');

  testWidgets('a selection shows a floating Cite toolbar, which cites it', (
    tester,
  ) async {
    await show(tester, 'Use the cache first.');
    expectNone(cite());
    await selectAll(tester);
    expectOne(cite());
    await tester.tap(cite());
    await tester.pumpAndSettle();
    expect(cited, ['Use the cache first.']);
    expectNone(cite());
  });

  testWidgets('Escape closes the Cite toolbar, and Tab then Enter cites the '
      'selection', (tester) async {
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
    addTearDown(
      () => tester.binding.handleAppLifecycleStateChanged(
        AppLifecycleState.inactive,
      ),
    );
    await show(tester, 'Use the cache first.');
    await selectAll(tester);
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expectNone(cite());

    await selectAll(tester);
    await tester.sendKeyEvent(LogicalKeyboardKey.tab);
    await tester.pumpAndSettle();
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
    expect(cited, ['Use the cache first.']);
  });

  testWidgets('a selection across table cells is selected as their text joined '
      'without separators', (tester) async {
    await show(tester, '| Name | Use |\n| Cache | fast |');
    await selectAll(tester);
    await tester.tap(cite());
    await tester.pumpAndSettle();
    expect(cited, ['NameUseCachefast']);
  });

  testWidgets('a selection over 8000 characters shows a disabled Shorten '
      'selection', (tester) async {
    await show(tester, 'a' * 8001);
    await selectAll(tester);
    expectOne(find.widgetWithText(GhostButton, 'Shorten selection'));
    expectNone(cite());
  });
}
