import 'package:flutter/material.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/rust/api/section.dart';
import 'package:liquid/src/workspace/code_block.dart';
import 'package:liquid/src/workspace/formula_field.dart';
import 'package:liquid/src/workspace/paste.dart';
import 'package:liquid/src/workspace/section/section_links.dart';
import 'package:liquid/src/workspace/section/section_paragraph.dart';
import 'package:liquid/src/workspace/table_block.dart';

import 'focus_kit.dart';
import 'page_kit.dart';

void main() {
  final kit = PageKit(statusBar: true);

  Finder outlineDashes() => find.byWidgetPredicate(
    (widget) => '${widget.key}'.contains('outline dash'),
  );

  Finder outlineHeadings() => find.byWidgetPredicate(
    (widget) => '${widget.key}'.contains('outline heading'),
  );

  List<List<String>> sections() => kit.fake.sectionsOf(kit.page);

  List<BridgeTextStyle> styles(int index) =>
      kit.fake.paraStyles[kit.blockAt(index)]!;

  List<BridgeBlockKind> kinds() => [
    for (final view in kit.fake.views[kit.page]!) view.kind,
  ];

  testWidgets('an empty Page makes one Section and keeps its caret', (
    tester,
  ) async {
    await kit.show(tester, const []);
    expect(find.text('Type to write.'), findsOneWidget);
    await tester.tap(find.text('Type to write.'));
    await tester.pump();
    await typeIn(tester, 'F');
    expect(sections(), [
      ['F'],
    ]);
    await typeIn(tester, 'ive days');
    await key(tester, LogicalKeyboardKey.enter);
    await typeIn(tester, 'Lisbon');
    expect(sections(), [
      ['Five days', 'Lisbon'],
    ]);
    expect(kit.applied(BridgeMutationKind.addSection), hasLength(1));
    expect(editorOf(tester, 0).caret, (para: 1, offset: 6));
  });

  testWidgets('a Section made from the first line recovers from a refusal', (
    tester,
  ) async {
    await kit.show(tester, const []);
    await tester.tap(find.text('Type to write.'));
    await tester.pump();
    await typeIn(tester, 'Lisbon');
    kit.fake.refuse = 'the replica is read-only';
    await typeIn(tester, '!');
    expect(editorOf(tester, 0).model.paras.single.text, 'Lisbon');
    kit.fake.refuse = null;
    await place(tester, 0, (para: 0, offset: 0));
    await typeIn(tester, 'Go ');
    expect(sections(), [
      ['Go Lisbon'],
    ]);
  });

  testWidgets('⏎ splits a Paragraph and ⌫ joins it, inside one Section', (
    tester,
  ) async {
    await kit.show(tester, const [TextPart('Lisbon Porto')]);
    await place(tester, 0, (para: 0, offset: 6));
    await key(tester, LogicalKeyboardKey.enter);
    expect(sections(), [
      ['Lisbon', ' Porto'],
    ]);
    await key(tester, LogicalKeyboardKey.backspace);
    expect(sections(), [
      ['Lisbon Porto'],
    ]);
    expect(editorOf(tester, 0).caret, (para: 0, offset: 6));
  });

  testWidgets('--- breaks a Section and ⌫ at its start joins it again', (
    tester,
  ) async {
    await kit.show(tester, const [TextPart('Plan\nIdeas')]);
    await place(tester, 0, (para: 0, offset: 4));
    await key(tester, LogicalKeyboardKey.enter);
    await typeIn(tester, '---');
    await key(tester, LogicalKeyboardKey.enter);
    expect(sections(), [
      ['Plan'],
      ['Ideas'],
    ]);
    expect(find.byKey(const Key('section-divider')), findsOneWidget);
    expect(editorOf(tester, 1).focus.hasFocus, isTrue);
    expect(editorOf(tester, 1).caret, (para: 0, offset: 0));

    await key(tester, LogicalKeyboardKey.backspace);
    expect(sections(), [
      ['Plan', 'Ideas'],
    ]);
    expect(editorOf(tester, 0).caret, (para: 1, offset: 0));
    await typeIn(tester, 'New ');
    expect(sections(), [
      ['Plan', 'New Ideas'],
    ]);
  });

  testWidgets('Markdown shortcuts set a Paragraph style; lists continue', (
    tester,
  ) async {
    await kit.show(tester, const [TextPart('')]);
    await place(tester, 0, (para: 0, offset: 0));
    await typeIn(tester, '- ');
    await typeIn(tester, 'Pack');
    await key(tester, LogicalKeyboardKey.enter);
    await typeIn(tester, 'Fly');
    await key(tester, LogicalKeyboardKey.enter);
    await key(tester, LogicalKeyboardKey.enter);
    expect(sections(), [
      ['Pack', 'Fly', ''],
    ]);
    expect(styles(0), [
      BridgeTextStyle.bullet,
      BridgeTextStyle.bullet,
      BridgeTextStyle.paragraph,
    ]);
  });

  testWidgets('``` turns a Paragraph into Code and ⌫ turns it back', (
    tester,
  ) async {
    await kit.show(tester, const [TextPart('Plan\nDay')]);
    await place(tester, 0, (para: 0, offset: 4));
    await key(tester, LogicalKeyboardKey.enter);
    await typeIn(tester, '```');
    expect(kinds(), [
      BridgeBlockKind.section,
      BridgeBlockKind.code,
      BridgeBlockKind.section,
    ]);
    expect(sections(), [
      ['Plan'],
      ['Day'],
    ]);
    expect(find.byType(CodeBlock), findsOneWidget);

    await key(tester, LogicalKeyboardKey.backspace);
    expect(kinds(), [BridgeBlockKind.section]);
    expect(sections(), [
      ['Plan', '', 'Day'],
    ]);
    expect(editorOf(tester, 0).caret, (para: 1, offset: 0));
  });

  testWidgets('arrows leave a Section for the Block next to it', (
    tester,
  ) async {
    await kit.show(tester, const [TextPart('One'), CodePart('x = 1')]);
    await tester.tap(find.byKey(const Key('page-title')));
    await key(tester, LogicalKeyboardKey.enter);
    expect(editorOf(tester, 0).focus.hasFocus, isTrue);
    await key(tester, LogicalKeyboardKey.arrowDown);
    expect(editorOf(tester, 0).focus.hasFocus, isFalse);
    await key(tester, LogicalKeyboardKey.arrowUp);
    expect(editorOf(tester, 0).focus.hasFocus, isTrue);
    expect(editorOf(tester, 0).caret, (para: 0, offset: 3));
  });

  testWidgets('a refused edit shows the stored text again', (tester) async {
    await kit.show(tester, const [TextPart('Lisbon')]);
    await place(tester, 0, (para: 0, offset: 6));
    kit.fake.refuse = 'the replica is read-only';
    await typeIn(tester, '!');
    expect(editorOf(tester, 0).model.paras.single.text, 'Lisbon');
    expect(
      find.text('Liquid did not save this change: the replica is read-only'),
      findsOneWidget,
    );
  });

  testWidgets('/table puts a Table between two Paragraphs', (tester) async {
    await kit.show(tester, const [TextPart('Plan\nIdeas')]);
    await place(tester, 0, (para: 0, offset: 4));
    await key(tester, LogicalKeyboardKey.enter);
    await typeIn(tester, '/');
    await typeIn(tester, 'table');
    await key(tester, LogicalKeyboardKey.enter);
    await key(tester, LogicalKeyboardKey.enter);
    expect(kinds(), [
      BridgeBlockKind.section,
      BridgeBlockKind.database,
      BridgeBlockKind.section,
    ]);
    expect(sections(), [
      ['Plan'],
      ['Ideas'],
    ]);
    expect(find.byType(TableBlock), findsOneWidget);
  });

  testWidgets('pasted lines become Paragraphs', (tester) async {
    await kit.show(tester, const [TextPart('Days')]);
    await place(tester, 0, (para: 0, offset: 0));
    editorOf(tester, 0).paste('One\nTwo\n');
    await tester.pumpAndSettle();
    expect(sections(), [
      ['One', 'Two', 'Days'],
    ]);
  });

  testWidgets(
    'a pasted link keeps the text the clipboard carries; a click opens it',
    (tester) async {
      await kit.show(tester, const [TextPart('Read ')]);
      final browsed = <String>[];
      Links.browse = (url) async => browsed.add(url);
      readClipboard = () async =>
          const Pasted(text: 'https://flutter.dev', linkTitle: 'Flutter');
      await place(tester, 0, (para: 0, offset: 5));
      await tester.sendKeyDownEvent(LogicalKeyboardKey.meta);
      await tester.sendKeyEvent(LogicalKeyboardKey.keyV);
      await tester.sendKeyUpEvent(LogicalKeyboardKey.meta);
      await tester.pumpAndSettle();
      expect(sections(), [
        ['Read Flutter'],
      ]);
      final para = editorOf(tester, 0).model.paras.single;
      expect(para.marksAt(5)[BridgeMarkKind.link]?.url, 'https://flutter.dev');
      final view = tester.state<ParagraphViewState>(
        find.byType(ParagraphView).first,
      );
      final box = view.renderParagraph!;
      final rect = box
          .getBoxesForSelection(
            TextSelection(
              baseOffset: view.toRendered(7, true),
              extentOffset: view.toRendered(8, true),
            ),
          )
          .first
          .toRect();
      await tester.tapAt(box.localToGlobal(rect.center));
      await tester.pump();
      expect(browsed, ['https://flutter.dev']);
    },
  );

  testWidgets('a pasted Page link takes the Page’s title', (tester) async {
    await kit.show(tester, const [TextPart('See ')]);
    await kit.workspace.rename(kit.page, 'Budget');
    await tester.pumpAndSettle();
    readClipboard = () async => Pasted(text: '$pageLink${kit.page}');
    await place(tester, 0, (para: 0, offset: 4));
    await tester.sendKeyDownEvent(LogicalKeyboardKey.meta);
    await tester.sendKeyEvent(LogicalKeyboardKey.keyV);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.meta);
    await tester.pumpAndSettle();
    expect(sections(), [
      ['See Budget'],
    ]);
  });

  testWidgets('⌘Z in a Section undoes through History', (tester) async {
    await kit.show(tester, const [TextPart('Hello')]);
    await place(tester, 0, (para: 0, offset: 5));
    await typeIn(tester, '!');
    await undo(tester);
    expect(kit.fake.undos, 1);
  }, variant: TargetPlatformVariant.only(TargetPlatform.macOS));

  testWidgets('a click below the last Block adds an empty Section there', (
    tester,
  ) async {
    await kit.show(tester, [const TextPart('One'), const TextPart('Two')]);
    await tester.tap(find.byKey(const Key('page-tail')));
    await tester.pumpAndSettle();
    expect(kit.texts, ['One', 'Two', '']);
    expect(editorOf(tester, 2).focus.hasFocus, isTrue);
  });

  testWidgets('a click below an empty last Section only focuses it', (
    tester,
  ) async {
    await kit.show(tester, [const TextPart('One'), const TextPart('')]);
    await tester.tap(find.byKey(const Key('page-tail')));
    await tester.pumpAndSettle();
    expect(kit.texts, ['One', '']);
    expect(editorOf(tester, 1).focus.hasFocus, isTrue);
  });

  testWidgets('a click below a Code Block that ends the Page adds a Section', (
    tester,
  ) async {
    await kit.show(tester, [const TextPart('One'), const CodePart('x')]);
    await tester.tap(find.byKey(const Key('page-tail')));
    await tester.pumpAndSettle();
    expect(kit.fake.views[kit.page]!.map((view) => view.kind), [
      BridgeBlockKind.section,
      BridgeBlockKind.code,
      BridgeBlockKind.section,
    ]);
    expect(editorOf(tester, 1).focus.hasFocus, isTrue);
  });

  testWidgets(
    '= in a Section opens a formula whose value stays in the Section',
    (tester) async {
      await kit.show(tester, const [TextPart('Spent ')]);
      kit.fake.computed['1+2'] = '3';
      await place(tester, 0, (para: 0, offset: 6));
      await typeIn(tester, '=');
      expect(find.byType(FormulaField), findsOneWidget);
      expect(sections(), [
        ['Spent '],
      ], reason: 'the = itself is not typed');

      tester.testTextInput.updateEditingValue(
        const TextEditingValue(
          text: '1+2',
          selection: TextSelection.collapsed(offset: 3),
        ),
      );
      await tester.pumpAndSettle();
      await key(tester, LogicalKeyboardKey.enter);
      await tester.pumpAndSettle();
      expect(sections(), [
        ['Spent 3'],
      ]);
      expect(find.byType(FormulaField), findsNothing);
      expect(editorOf(tester, 0).caret, (
        para: 0,
        offset: 7,
      ), reason: 'after the value');
    },
  );

  testWidgets('a space right after = closes the formula and keeps a plain =', (
    tester,
  ) async {
    await kit.show(tester, const [TextPart('Spent ')]);
    await place(tester, 0, (para: 0, offset: 6));
    await typeIn(tester, '=');
    expect(find.byType(FormulaField), findsOneWidget);
    await key(tester, LogicalKeyboardKey.space);
    await tester.pumpAndSettle();
    expect(find.byType(FormulaField), findsNothing);
    expect(sections(), [
      ['Spent = '],
    ]);
    expect(editorOf(tester, 0).caret, (para: 0, offset: 8));
  });

  testWidgets('= after a letter in a Section opens no formula', (tester) async {
    await kit.show(tester, const [TextPart('Spent')]);
    await place(tester, 0, (para: 0, offset: 5));
    await typeIn(tester, '=');
    expect(find.byType(FormulaField), findsNothing);
    expect(sections(), [
      ['Spent='],
    ]);
  });

  testWidgets('a click on a value edits its formula, which replaces the chip', (
    tester,
  ) async {
    await kit.show(tester, const [TextPart('Spent ')]);
    kit.fake.computed['1+2'] = '3';
    kit.fake.computed['1+2*2'] = '5';
    await place(tester, 0, (para: 0, offset: 6));
    await typeIn(tester, '=');
    tester.testTextInput.updateEditingValue(
      const TextEditingValue(
        text: '1+2',
        selection: TextSelection.collapsed(offset: 3),
      ),
    );
    await tester.pumpAndSettle();
    await key(tester, LogicalKeyboardKey.enter);
    expect(sections(), [
      ['Spent 3'],
    ]);

    final paragraph = tester
        .state<ParagraphViewState>(find.byType(ParagraphView).first)
        .renderParagraph!;
    final box = paragraph
        .getBoxesForSelection(
          const TextSelection(baseOffset: 6, extentOffset: 7),
        )
        .single;
    final left = box.toRect().centerLeft + const Offset(2, 0);
    await tester.tapAt(paragraph.localToGlobal(left));
    await tester.pumpAndSettle();
    expect(find.byType(FormulaField), findsOneWidget);
    tester.testTextInput.updateEditingValue(
      const TextEditingValue(
        text: '1+2*2',
        selection: TextSelection.collapsed(offset: 5),
      ),
    );
    await tester.pumpAndSettle();
    await key(tester, LogicalKeyboardKey.enter);
    expect(sections(), [
      ['Spent 5'],
    ]);
  });

  testWidgets(
    'a Section with three headings shows an outline a click follows',
    (tester) async {
      await kit.show(tester, const [TextPart('Plan\nDays\nFood\nRest')]);
      final model = editorOf(tester, 0).model;
      model.restyle(0, BridgeTextStyle.heading1);
      model.restyle(1, BridgeTextStyle.heading2);
      await tester.pump();
      expect(outlineDashes(), findsNothing);
      model.restyle(2, BridgeTextStyle.heading3);
      await tester.pump();
      expect(outlineDashes(), findsNWidgets(3));
      final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
      await mouse.addPointer(location: Offset.zero);
      addTearDown(mouse.removePointer);
      await mouse.moveTo(tester.getCenter(outlineDashes().first));
      await tester.pumpAndSettle();
      expect(outlineHeadings(), findsNWidgets(3));
      await tester.tap(outlineHeadings().at(2));
      await tester.pumpAndSettle();
      expect(editorOf(tester, 0).caret, (para: 2, offset: 0));
    },
  );
}
