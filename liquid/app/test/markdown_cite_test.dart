import 'package:flutter/material.dart';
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
        .selectAll(.keyboard);
    await tester.pumpAndSettle();
  }

  Finder cite() => find.widgetWithText(GhostButton, 'Cite');

  testWidgets('Escape closes the Cite toolbar, and Tab then Enter cites the '
      'selection', (tester) async {
    tester.binding.handleAppLifecycleStateChanged(.resumed);
    addTearDown(() => tester.binding.handleAppLifecycleStateChanged(.inactive));
    await show(tester, 'Use the cache first.');
    await selectAll(tester);
    await key(tester, .escape);
    expectNone(cite());

    await selectAll(tester);
    await key(tester, .tab);
    await key(tester, .enter);
    expect(cited, ['Use the cache first.']);
  });

  testWidgets('a selection across table cells is selected as their text joined '
      'without separators', (tester) async {
    ChatMarkdown.read = (text) => plainMarkdown(text, true);
    final cited = <String>[];
    await pumpApp(
      tester,
      Scaffold(
        body: SingleChildScrollView(
          child: MarkdownView(
            text: '| Name | Use |\n| Cache | fast |',
            chat: true,
            onCite: cited.add,
          ),
        ),
      ),
    );
    await tester.tapAt(
      tester.getTopLeft(find.byType(RichText).first) + const Offset(2, 2),
    );
    await tester.pump();
    tester
        .state<SelectableRegionState>(find.byType(SelectableRegion))
        .selectAll(.keyboard);
    await tester.pumpAndSettle();
    await tap(tester, find.widgetWithText(GhostButton, 'Cite'));
    expect(cited, ['NameUseCachefast']);
  });

  testWidgets('a growing reply hands its new piece to one growing reader', (
    tester,
  ) async {
    ChatMarkdown.read = (text) => plainMarkdown(text, true);
    final grow = ChatMarkdown.grow;
    addTearDown(() => ChatMarkdown.grow = grow);
    var grown = 0;
    ChatMarkdown.grow = () {
      grown++;
      return grow();
    };
    for (final text in ['One', 'One two']) {
      await pumpApp(
        tester,
        Scaffold(body: MarkdownView(text: text, chat: true)),
      );
    }
    expect(grown, 1);
  });

  testWidgets('a selection over 8000 characters shows a disabled Shorten '
      'selection', (tester) async {
    await show(tester, 'a' * 8001);
    await selectAll(tester);
    expectOne(find.widgetWithText(GhostButton, 'Shorten selection'));
    expectNone(cite());
  });
}
