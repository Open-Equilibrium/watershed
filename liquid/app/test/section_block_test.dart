import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/section.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/workspace/formula_field.dart';
import 'package:liquid/src/workspace/page_views.dart';
import 'package:liquid/src/workspace/section/section_editor.dart';
import 'package:liquid/src/workspace/section/section_paragraph.dart';
import 'package:liquid/src/workspace/section_block.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'fake_workspace.dart';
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
    expectOne(find.byKey(const Key('section-divider')));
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

  int reads() => kit.fake.asked
      .where((query) => query.kind == BridgeQueryKind.section)
      .length;

  testWidgets('typing reads the Section back once it pauses, not per key', (
    tester,
  ) async {
    await kit.show(tester, const [TextPart('Plan')]);
    await place(tester, 0, (para: 0, offset: 4));
    final before = reads();
    for (final letter in 's for Rome'.split('')) {
      strike(tester, letter);
      await tester.pump(readBackPause ~/ 2);
    }
    expect(sections(), [
      ['Plans for Rome'],
    ]);
    expect(reads(), before);
    await tester.pump(readBackPause);
    expect(reads(), before + 1);
    await tester.pump(readBackPause * 3);
    expect(reads(), before + 1);
  });

  void elsewhere(void Function(String block) change) {
    final block = kit.blockAt(0);
    change(block);
    kit.fake.announce(
      BridgeResource(
        kind: BridgeResourceKind.block,
        page: kit.page,
        block: block,
      ),
    );
  }

  testWidgets('a change from elsewhere right after a key shows without waiting '
      'for the pause', (tester) async {
    await kit.show(tester, const [TextPart('Plan')]);
    await place(tester, 0, (para: 0, offset: 4));
    final before = reads();
    strike(tester, 's');
    await tester.pump();
    elsewhere((block) => kit.fake.texts[block] = '${marker}Our Plans');
    await tester.pumpAndSettle();
    expect(editorOf(tester, 0).model.paras.single.text, 'Our Plans');
    expect(reads(), before + 1);
    await tester.pump(readBackPause * 3);
    expect(reads(), before + 1);
  });

  testWidgets('a Section that leaves the screen before the pause is read when '
      'it shows again', (tester) async {
    await kit.show(tester, const [TextPart('Plan')]);
    await place(tester, 0, (para: 0, offset: 4));
    await typeIn(tester, 's');
    await tester.pumpWidget(const SizedBox());
    await tester.pump(readBackPause * 3);
    expect(tester.takeException(), isNull);
  });

  List<int> indents(WidgetTester tester) => [
    for (final para in editorOf(tester, 0).model.paras) para.indent,
  ];

  testWidgets('a paragraph takes the indent it was given elsewhere', (
    tester,
  ) async {
    await kit.show(tester, const [TextPart('Plan\nIdeas')]);
    elsewhere((block) => kit.fake.paraIndents[block] = [0, 2]);
    await tester.pumpAndSettle();
    expect(indents(tester), [0, 2]);
  });

  testWidgets('Undo after ⇥ gives a paragraph its indent back', (tester) async {
    await kit.show(tester, const [
      TextPart('Plan\nIdeas', BridgeTextStyle.bullet),
    ]);
    await place(tester, 0, (para: 1, offset: 0));
    await key(tester, LogicalKeyboardKey.tab);
    expect(indents(tester), [0, 1]);
    expect(kit.fake.paraIndents[kit.blockAt(0)], [0, 1]);
    kit.fake.takeBack = () =>
        elsewhere((block) => kit.fake.paraIndents[block] = [0, 0]);
    await kit.workspace.undo();
    await tester.pumpAndSettle();
    expect(indents(tester), [0, 0]);
  });

  testWidgets('a selection in one of several paragraphs added since the '
      'Section was opened takes a link', (tester) async {
    await kit.show(tester, const [TextPart('Plan')]);
    await place(tester, 0, (para: 0, offset: 4));
    for (final line in ['One', 'Two']) {
      await key(tester, LogicalKeyboardKey.enter);
      await typeIn(tester, line);
    }
    editorOf(tester, 0).select((para: 2, offset: 0), (para: 2, offset: 3));
    await tester.pump();
    await chord(tester, LogicalKeyboardKey.meta, LogicalKeyboardKey.keyK);
    await tester.enterText(find.byKey(const Key('link address')), 'plan.dev');
    await tap(tester, find.text('Add link').last);
    final added = editorOf(tester, 0).model.paras[2];
    expect(added.marksAt(0)[BridgeMarkKind.link]?.url, 'https://plan.dev');
  });

  testWidgets('a change from elsewhere that arrives while typed text is being '
      'written shows once the write is done', (tester) async {
    await kit.show(tester, const [TextPart('Plan')]);
    await place(tester, 0, (para: 0, offset: 4));
    String shown() => editorOf(tester, 0).model.paras.single.text;
    final acknowledged = kit.fake.ackGate = Completer<void>();
    await typeIn(tester, 's');
    elsewhere((block) => kit.fake.texts[block] = '${marker}Our Plans');
    await tester.pumpAndSettle();
    expect(shown(), 'Plans');
    acknowledged.complete();
    await tester.pumpAndSettle();
    expect(shown(), 'Our Plans');
  });

  testWidgets('a change from elsewhere that arrives while typed text is being '
      'written shows even when that write fails', (tester) async {
    await kit.show(tester, const [TextPart('Plan')]);
    await place(tester, 0, (para: 0, offset: 4));
    String shown() => editorOf(tester, 0).model.paras.single.text;
    final gate = kit.fake.gate = Completer<void>();
    kit.fake
      ..gatedKinds = {BridgeMutationKind.editSection}
      ..refuseNext = 1;
    await typeIn(tester, 's');
    elsewhere((block) => kit.fake.texts[block] = '${marker}Our Plan');
    await tester.pumpAndSettle();
    expect(shown(), 'Plans');
    gate.complete();
    await tester.pumpAndSettle();
    expect(shown(), 'Our Plan');
  });

  testWidgets('a Page keeps the heights of its Blocks as one value and reads '
      'them back at once', (tester) async {
    await kit.show(tester, [
      for (var index = 0; index < 6; index++) TextPart('Plan $index'),
    ]);
    await tester.pump(const Duration(seconds: 2));
    bool heights(String key) => key.startsWith('flow height');
    expect(kit.fake.device.keys.where(heights), hasLength(1));

    final shown = kit.workspace.currentPage.value!;
    final views = [for (var at = 0; at < 6; at++) shown.at(at)!.id];
    kit.fake.recalled.clear();
    final again = PageViews(kit.workspace, kit.page);
    addTearDown(again.dispose);
    await tester.runAsync(() => again.viewAt(0));
    expect(kit.fake.recalled.where(heights), hasLength(1));
    for (final view in views) {
      expect(again.floorOf(view), shown.floorOf(view)!.roundToDouble());
    }
  });

  testWidgets('⏎ in the title of a Page with only Tables starts a Section', (
    tester,
  ) async {
    await kit.show(tester, const [TablePart([])]);
    await tester.tap(find.byKey(const Key('page-title')));
    await key(tester, LogicalKeyboardKey.enter);
    await typeIn(tester, 'x');
    expect(sections(), [
      ['x'],
    ]);
  });

  testWidgets(
    'a second ⏎ in the title of a Page with only Tables, while the Section is being written, starts no second Section',
    (tester) async {
      await kit.show(tester, const [TablePart([])]);
      await tester.tap(find.byKey(const Key('page-title')));
      kit.fake.gate = Completer<void>();
      kit.fake.gatedKinds = {BridgeMutationKind.addSection};
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      kit.fake.gate!.complete();
      await tester.pumpAndSettle();
      expect(sections(), [
        [''],
      ]);
    },
  );

  testWidgets(
    'a click below a Section that ends in text adds a paragraph to it',
    (tester) async {
      await kit.show(tester, const [TextPart('Hello')]);
      await tap(tester, find.byKey(const Key('page-tail')));
      expect(kit.fake.views[kit.page], hasLength(1));
      expectNone(find.byType(SectionDivider));
      expect(sections(), [
        ['Hello', ''],
      ]);
      expect(editorOf(tester, 0).caret, (para: 1, offset: 0));
    },
  );

  testWidgets('a click while the Section above is read still joins into it', (
    tester,
  ) async {
    await kit.show(tester, const [TextPart('Intro'), TextPart('Below')]);
    await place(tester, 1, (para: 0, offset: 0));
    kit.fake.deferReads(BridgeQueryKind.section);
    await key(tester, LogicalKeyboardKey.backspace);
    await tester.tap(find.byKey(const Key('page-title')));
    await tester.pump();
    for (final read in [...kit.fake.deferred!]) {
      read.complete();
    }
    await tester.pumpAndSettle();
    expect(kit.applied(BridgeMutationKind.joinSection), hasLength(1));
  });

  testWidgets(
    'a click below a Section whose last paragraph is empty only moves the caret there',
    (tester) async {
      await kit.show(tester, const [TextPart('Hello')]);
      await place(tester, 0, (para: 0, offset: 5));
      await key(tester, LogicalKeyboardKey.enter);
      await tap(tester, find.byKey(const Key('page-tail')));
      expect(kit.fake.views[kit.page], hasLength(1));
      expect(sections(), [
        ['Hello', ''],
      ]);
      expect(editorOf(tester, 0).caret, (para: 1, offset: 0));
    },
  );

  testWidgets(
    'a click below a Section with typed text still in flight adds the paragraph after that text',
    (tester) async {
      await kit.show(tester, const [TextPart('Hello')]);
      await place(tester, 0, (para: 0, offset: 5));
      kit.fake.gate = Completer<void>();
      kit.fake.gatedKinds = {BridgeMutationKind.editSection};
      await typeIn(tester, ' world');
      await tester.tap(find.byKey(const Key('page-tail')));
      kit.fake.gate!.complete();
      await tester.pumpAndSettle();
      expect(sections(), [
        ['Hello world', ''],
      ]);
      expect(editorOf(tester, 0).caret, (para: 1, offset: 0));
    },
  );

  testWidgets(
    'typing right after a click below a focused Section lands in the paragraph that click adds',
    (tester) async {
      await kit.show(tester, const [TextPart('Hello')]);
      await place(tester, 0, (para: 0, offset: 5));
      kit.fake.gate = Completer<void>();
      kit.fake.gatedKinds = {BridgeMutationKind.editSection};
      await tester.tap(find.byKey(const Key('page-tail')));
      await typeIn(tester, 'Next');
      kit.fake.gate!.complete();
      await tester.pumpAndSettle();
      expect(sections(), [
        ['Hello', 'Next'],
      ]);
      expect(editorOf(tester, 0).caret, (para: 1, offset: 4));
    },
  );

  testWidgets('a click below a Page that cannot be written raises no error', (
    tester,
  ) async {
    await kit.show(tester, const [TextPart('Hello')]);
    kit.fake.refuse = 'read-only';
    await tap(tester, find.byKey(const Key('page-tail')));
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    '↓ in the title of a long Page moves into its first Section, not to a new one at the end',
    (tester) async {
      await kit.show(tester, [
        for (var table = 0; table < 120; table++) const TablePart([]),
        const TextPart('Hello'),
      ]);
      await tester.tap(find.byKey(const Key('page-title')));
      await key(tester, LogicalKeyboardKey.arrowDown);
      await tester.pumpAndSettle();
      expect(sections(), [
        ['Hello'],
      ]);
      expect(kit.fake.views[kit.page], hasLength(121));
    },
  );

  testWidgets(
    '↓ in the title waits for the Section window, then lands on that Section',
    (tester) async {
      await kit.show(tester, [
        const CodePart('x = 1'),
        for (var table = 0; table < 120; table++) const TablePart([]),
        const TextPart('Hello'),
      ]);
      final section = kit.fake.views[kit.page]![121].id;
      final views = PageViews(kit.workspace, kit.page);
      addTearDown(views.dispose);
      await views.viewAt(0);
      views.caretAfter(-1, sectionFirst: true);
      expect(views.caret.value, isNull);
      await views.viewAt(121);
      expect(views.caret.value?.view, section);
      expect(views.textFrom(0, 1)?.id, section);
    },
  );

  testWidgets(
    '↓ in the title of a Page with only a Code Block enters that Block',
    (tester) async {
      await kit.show(tester, const [CodePart('x = 1')]);
      final views = PageViews(kit.workspace, kit.page);
      addTearDown(views.dispose);
      await views.viewAt(0);
      views.caretAfter(-1, sectionFirst: true);
      expect(views.caret.value?.view, kit.fake.views[kit.page]!.single.id);
      expect(kit.fake.views[kit.page], hasLength(1));
    },
  );

  testWidgets(
    '↓ in the title, then a click into a Table before its reads finish, starts no Section and moves nothing',
    (tester) async {
      await kit.show(tester, [
        TablePart(expenses),
        for (var table = 0; table < 119; table++) const TablePart([]),
      ]);
      await tester.tap(find.byKey(const Key('page-title')));
      final scroll = find.byType(CustomScrollView).last;
      final top = tester.widget<CustomScrollView>(scroll).controller!.offset;
      kit.fake.deferReads(BridgeQueryKind.views);
      await key(tester, LogicalKeyboardKey.arrowDown);
      await tap(
        tester,
        kit.inTable(find.byKey(const ValueKey('cell r1 name'))),
      );
      kit.fake.resumeReads();
      await tester.pumpAndSettle();
      expect(kit.applied(BridgeMutationKind.addSection), isEmpty);
      expect(kit.fake.views[kit.page], hasLength(120));
      expect(kit.workspace.currentPage.value?.caret.value, isNull);
      expect(tester.widget<CustomScrollView>(scroll).controller!.offset, top);
    },
  );

  testWidgets('a click below the Blocks while arranging adds nothing', (
    tester,
  ) async {
    await kit.show(tester, const [TextPart('Hello')]);
    await tap(tester, find.byKey(const Key('arrange')));
    await tap(tester, find.byKey(const Key('page-tail')));
    expect(sections(), [
      ['Hello'],
    ]);
    expect(kit.fake.views[kit.page], hasLength(1));
  });

  testWidgets('the caret is as tall as the text and centred on its glyphs', (
    tester,
  ) async {
    await kit.show(tester, const [TextPart('Hello')]);
    final view = tester.state<ParagraphViewState>(
      find.byType(ParagraphView).first,
    );
    final size = paragraphMetrics(BridgeTextStyle.paragraph).$1;
    final caret = view.caretRect(view.toRendered(5, false));
    final glyph = view.renderParagraph!
        .getBoxesForSelection(
          const TextSelection(baseOffset: 4, extentOffset: 5),
        )
        .single
        .toRect();
    expect(caret.height, closeTo(size, 1));
    expect((caret.center.dy - glyph.center.dy).abs(), lessThanOrEqualTo(1));
  });

  testWidgets(
    '↓ in the title moves into the first Section after a click cancelled an earlier ↓ from the title',
    (tester) async {
      await kit.show(tester, [
        TablePart(expenses),
        for (var table = 0; table < 119; table++) const TablePart([]),
        const TextPart('Hello'),
      ]);
      await tester.tap(find.byKey(const Key('page-title')));
      kit.fake.deferReads(BridgeQueryKind.views);
      await key(tester, LogicalKeyboardKey.arrowDown);
      await tester.tap(kit.inTable(find.byKey(const ValueKey('cell r1 name'))));
      await tester.tap(find.byKey(const Key('page-title')));
      await key(tester, LogicalKeyboardKey.arrowDown);
      kit.fake.resumeReads();
      await tester.pumpAndSettle();
      expect(FocusManager.instance.primaryFocus?.debugLabel, 'Section');
    },
  );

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

  testWidgets('a space right after = closes the formula and keeps a plain =', (
    tester,
  ) async {
    await kit.show(tester, const [TextPart('Spent ')]);
    await place(tester, 0, (para: 0, offset: 6));
    await typeIn(tester, '=');
    expectOne(find.byType(FormulaField));
    await key(tester, LogicalKeyboardKey.space);
    await tester.pumpAndSettle();
    expectNone(find.byType(FormulaField));
    expect(sections(), [
      ['Spent = '],
    ]);
    expect(editorOf(tester, 0).caret, (para: 0, offset: 8));
  });

  testWidgets('a formula closed by a click elsewhere keeps focus where the '
      'click put it', (tester) async {
    await kit.show(tester, const [TextPart('Spent ')]);
    await place(tester, 0, (para: 0, offset: 6));
    await typeIn(tester, '=');
    expectOne(find.byType(FormulaField));
    await tap(tester, find.byKey(const Key('page-title')));
    expectNone(find.byType(FormulaField));
    expect(FocusManager.instance.primaryFocus?.debugLabel, 'Page title');
  });

  testWidgets('Escape closes the formula and returns focus to the Section', (
    tester,
  ) async {
    await kit.show(tester, const [TextPart('Spent ')]);
    await place(tester, 0, (para: 0, offset: 6));
    await typeIn(tester, '=');
    await key(tester, LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expectNone(find.byType(FormulaField));
    expect(editorOf(tester, 0).focus.hasFocus, isTrue);
  });

  testWidgets('a formula whose references load after input came shows no '
      'popover', (tester) async {
    await kit.show(tester, const [TextPart('Spent ')]);
    await place(tester, 0, (para: 0, offset: 6));
    kit.fake.deferReads(BridgeQueryKind.tables);
    await typeIn(tester, '=');
    kit.workspace.dropPendingPlacements();
    kit.fake.resumeReads();
    await tester.pumpAndSettle();
    expectNone(find.byType(FormulaField));
  });

  testWidgets('Save in the link dialog and in the Edit link dialog opened from '
      'the hover card returns focus to the Section', (tester) async {
    await kit.show(tester, const [TextPart('Read the plan')]);
    await tester.tap(find.byKey(const Key('page-title')));
    await tester.pump();
    editorOf(tester, 0).focus.requestFocus();
    editorOf(tester, 0).select((para: 0, offset: 9), (para: 0, offset: 13));
    await tester.pump();
    await chord(tester, LogicalKeyboardKey.meta, LogicalKeyboardKey.keyK);
    await tester.enterText(find.byKey(const Key('link address')), 'plan.dev');
    kit.workspace.dropPendingPlacements();
    await tap(tester, find.text('Add link').last);
    expectNone(find.byKey(const Key('link address')));
    expect(editorOf(tester, 0).focus.hasFocus, isTrue);
    await tester.tap(find.byKey(const Key('page-title')));
    await tester.pump();
    final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
    await mouse.addPointer(location: Offset.zero);
    final view = tester.state<ParagraphViewState>(
      find.byType(ParagraphView).first,
    );
    final box = view.renderParagraph!;
    final rect = box
        .getBoxesForSelection(
          TextSelection(
            baseOffset: view.toRendered(11, true),
            extentOffset: view.toRendered(12, true),
          ),
        )
        .first
        .toRect();
    await mouse.moveTo(box.localToGlobal(rect.center));
    await tester.pumpAndSettle();
    await tap(tester, find.text('Edit'));
    await tester.enterText(find.byKey(const Key('link address')), 'plan.dev/2');
    kit.workspace.dropPendingPlacements();
    await tap(tester, find.text('Save'));
    expectNone(find.byKey(const Key('link address')));
    expect(editorOf(tester, 0).focus.hasFocus, isTrue);
    await mouse.removePointer();
    await tester.pumpAndSettle();
  });

  testWidgets(
    'a formula whose value loads after a click came keeps that click',
    (tester) async {
      await kit.show(tester, const [TextPart('Spent ')]);
      kit.fake.computed['1+2'] = '3';
      await place(tester, 0, (para: 0, offset: 6));
      await typeIn(tester, '=');
      tester.testTextInput.updateEditingValue(
        const TextEditingValue(
          text: '1+2',
          selection: TextSelection.collapsed(offset: 3),
        ),
      );
      await tester.pumpAndSettle();
      kit.fake.deferReads(BridgeQueryKind.section);
      await key(tester, LogicalKeyboardKey.enter);
      kit.workspace.dropPendingPlacements();
      editorOf(tester, 0).select((para: 0, offset: 0));
      kit.fake.resumeReads();
      await tester.pumpAndSettle();
      expect(editorOf(tester, 0).caret, (para: 0, offset: 0));
    },
  );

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
    expectOne(find.byType(FormulaField));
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
      expectNone(outlineDashes());
      model.restyle(2, BridgeTextStyle.heading3);
      await tester.pump();
      expect(outlineDashes(), findsNWidgets(3));
      final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
      await mouse.addPointer(location: Offset.zero);
      addTearDown(mouse.removePointer);
      await mouse.moveTo(tester.getCenter(outlineDashes().first));
      await tester.pumpAndSettle();
      expect(outlineHeadings(), findsNWidgets(3));
      await tap(tester, outlineHeadings().at(2));
      expect(editorOf(tester, 0).caret, (para: 2, offset: 0));
    },
  );

  testWidgets(
    'a click below a Section whose typed text is still saving adds the paragraph after that text, while the Section is off screen',
    (tester) async {
      await kit.show(tester, [
        for (var table = 0; table < 120; table++) const TablePart([]),
        const TextPart('Hello'),
      ]);
      final scroll = find.byType(CustomScrollView).last;
      for (var drag = 0; drag < 3; drag++) {
        await tester.drag(scroll, const Offset(0, -10000));
        await tester.pumpAndSettle();
      }
      await place(tester, 0, (para: 0, offset: 5));
      kit.fake.gate = Completer<void>();
      kit.fake.gatedKinds = {BridgeMutationKind.editSection};
      await typeIn(tester, ' world');
      for (var drag = 0; drag < 3; drag++) {
        await tester.drag(scroll, const Offset(0, 10000));
        await tester.pumpAndSettle();
      }
      expectNone(find.byType(SectionEditor));
      final views = kit.workspace.currentPage.value!;
      views.caretAfter(views.count! - 1);
      await tester.pumpAndSettle();
      kit.fake.gate!.complete();
      await tester.pumpAndSettle();
      expect(sections(), [
        ['Hello world', ''],
      ]);
    },
  );

  testWidgets(
    '⏎ in the title of a long Page with only Tables enters the new Section once the view list shows it',
    (tester) async {
      await kit.show(tester, [
        for (var table = 0; table < 120; table++) const TablePart([]),
      ]);
      await tester.tap(find.byKey(const Key('page-title')));
      kit.fake.gate = Completer<void>();
      kit.fake.gatedKinds = {BridgeMutationKind.addSection};
      await key(tester, LogicalKeyboardKey.enter);
      kit.fake.deferReads(BridgeQueryKind.views);
      kit.fake.gate!.complete();
      await tester.pumpAndSettle();
      expect(sections(), [
        [''],
      ]);
      kit.fake.resumeReads();
      for (
        var frame = 0;
        frame < 20 && find.byType(SectionEditor).evaluate().isEmpty;
        frame++
      ) {
        await tester.pump();
      }
      expectOne(find.byType(SectionEditor));
      expect(editorOf(tester, 0).focus.hasFocus, isTrue);
    },
  );

  testWidgets(
    '↓ in the title, then a click into a Table while the new Section is saving, moves no caret',
    (tester) async {
      await kit.show(tester, [TablePart(expenses)]);
      await tester.tap(find.byKey(const Key('page-title')));
      kit.fake.gate = Completer<void>();
      kit.fake.gatedKinds = {BridgeMutationKind.addSection};
      await key(tester, LogicalKeyboardKey.arrowDown);
      await tester.tap(kit.inTable(find.byKey(const ValueKey('cell r1 name'))));
      kit.fake.gate!.complete();
      await tester.pumpAndSettle();
      expect(sections(), [
        [''],
      ]);
      expect(editorOf(tester, 0).focus.hasFocus, isFalse);
    },
  );

  testWidgets(
    'a newer navigation cancels an older one still saving its Section',
    (tester) async {
      await kit.show(tester, const [TextPart('Hello'), TablePart([])]);
      final views = PageViews(kit.workspace, kit.page);
      addTearDown(views.dispose);
      await views.viewAt(0);
      final hello = kit.fake.views[kit.page]![0].id;
      kit.fake.gate = Completer<void>();
      kit.fake.gatedKinds = {BridgeMutationKind.addSection};
      views.caretAfter(1);
      views.caretAfter(-1, sectionFirst: true);
      expect(views.caret.value?.view, hello);
      kit.fake.gate!.complete();
      await tester.pumpAndSettle();
      expect(views.caret.value?.view, hello);
    },
  );

  testWidgets(
    '⏎ in the title of a Page with exactly 100 Tables moves the caret into the new Section',
    (tester) async {
      await kit.show(tester, [
        for (var table = 0; table < 100; table++) const TablePart([]),
      ]);
      await tester.tap(find.byKey(const Key('page-title')));
      await key(tester, LogicalKeyboardKey.enter);
      expect(
        kit.workspace.currentPage.value!.lastFocused,
        kit.fake.views[kit.page]![100].id,
      );
      expect(editorOf(tester, 0).focus.hasFocus, isTrue);
      await tester.pumpAndSettle();
      final view = tester.getRect(find.byType(CustomScrollView).last);
      final editor = tester.getRect(section(0));
      expect(editor.top, greaterThanOrEqualTo(view.top));
      expect(editor.bottom, lessThanOrEqualTo(view.bottom));
    },
  );

  testWidgets(
    '↓ in the title onto a Code Block still loading, then a click into a Table, leaves the caret out of the Code Block',
    (tester) async {
      await kit.show(
        tester,
        [const CodePart('x = 1'), TablePart(expenses)],
        before: () => kit.fake.deferReads(BridgeQueryKind.code),
        settle: false,
      );
      await tester.tap(find.byKey(const Key('page-title')));
      await tester.sendKeyEvent(LogicalKeyboardKey.arrowDown);
      await tester.pump();
      await tester.tap(kit.inTable(find.byKey(const ValueKey('cell r1 name'))));
      kit.workspace.dropPendingPlacements();
      kit.fake.resumeReads();
      await tester.pumpAndSettle();
      expect(
        tester
            .widget<TextField>(find.byKey(const Key('code')))
            .focusNode!
            .hasFocus,
        isFalse,
      );
    },
  );

  testWidgets(
    'a click below a mounted Section whose editor is still loading adds the paragraph once the Section has loaded',
    (tester) async {
      await kit.show(tester, const [
        TextPart('Hello'),
      ], before: () => kit.fake.deferReads(BridgeQueryKind.section));
      final views = kit.workspace.currentPage.value!;
      views.caretAfter(views.count! - 1);
      kit.fake.resumeReads();
      await tester.pumpAndSettle();
      expect(sections(), [
        ['Hello', ''],
      ]);
      expect(editorOf(tester, 0).caret, (para: 1, offset: 0));
    },
  );

  testWidgets(
    'a click below a focused Section whose typed text is still saving types into the new paragraph',
    (tester) async {
      await kit.show(tester, const [TextPart('Hello')]);
      await place(tester, 0, (para: 0, offset: 5));
      kit.fake.gate = Completer<void>();
      kit.fake.gatedKinds = {BridgeMutationKind.editSection};
      await typeIn(tester, ' world');
      final views = kit.workspace.currentPage.value!;
      views.caretAfter(views.count! - 1);
      await tester.pump();
      await typeIn(tester, '!');
      kit.fake.gate!.complete();
      await tester.pumpAndSettle();
      expect(sections(), [
        ['Hello world', '!'],
      ]);
    },
  );

  testWidgets(
    'a Section split whose write is still saving moves no caret after a click into a Table',
    (tester) async {
      await kit.show(tester, [
        const TextPart('Plan\nIdeas'),
        TablePart(expenses),
      ]);
      await place(tester, 0, (para: 0, offset: 4));
      await key(tester, LogicalKeyboardKey.enter);
      await typeIn(tester, '---');
      kit.fake.gate = Completer<void>();
      kit.fake.gatedKinds = {BridgeMutationKind.breakSection};
      await key(tester, LogicalKeyboardKey.enter);
      await tester.tap(kit.inTable(find.byKey(const ValueKey('cell r1 name'))));
      kit.fake.gate!.complete();
      await tester.pumpAndSettle();
      expect(editorOf(tester, 1).focus.hasFocus, isFalse);
    },
  );

  testWidgets(
    'a Section split whose write is still saving cancels its caret move when the Command Center takes the keyboard',
    (tester) async {
      await kit.show(tester, const [TextPart('Plan\nIdeas')]);
      await place(tester, 0, (para: 0, offset: 4));
      await key(tester, LogicalKeyboardKey.enter);
      await typeIn(tester, '---');
      kit.fake.gate = Completer<void>();
      kit.fake.gatedKinds = {BridgeMutationKind.breakSection};
      await key(tester, LogicalKeyboardKey.enter);
      await chord(tester, LogicalKeyboardKey.metaLeft, LogicalKeyboardKey.keyK);
      kit.fake.gate!.complete();
      await tester.pumpAndSettle();
      expect(sections(), [
        ['Plan'],
        ['Ideas'],
      ]);
      expectOne(find.byKey(const Key('command center')));
      expect(editorOf(tester, 1).focus.hasFocus, isFalse);
    },
  );

  testWidgets(
    'a title ↓ onto a Section below uneven Blocks reveals and focuses it',
    (tester) async {
      await kit.show(tester, [
        for (var table = 0; table < 40; table++) const TablePart([]),
        for (var table = 0; table < 40; table++)
          TablePart([
            for (var number = 1; number <= 15; number++) namedRow(number),
          ]),
        const TextPart('Hello'),
        for (var table = 0; table < 20; table++)
          TablePart([
            for (var number = 1; number <= 15; number++) namedRow(number),
          ]),
      ]);
      await tester.tap(find.byKey(const Key('page-title')));
      await key(tester, LogicalKeyboardKey.arrowDown);
      expect(editorOf(tester, 0).focus.hasFocus, isTrue);
    },
  );

  testWidgets(
    'a caret target past the end of a loaded Section lands at its end',
    (tester) async {
      await kit.show(tester, const [TextPart('Hello')]);
      final views = kit.workspace.currentPage.value!;
      views.moveCaret(Caret(kit.fake.views[kit.page]![0].id, 99));
      await tester.pumpAndSettle();
      expect(editorOf(tester, 0).caret, (para: 0, offset: 5));
      expect(views.caret.value, isNull);
    },
  );

  testWidgets(
    'a caret at either end of a Section taller than the viewport stays in view',
    (tester) async {
      await kit.show(tester, [
        TextPart(
          [for (var line = 0; line < 60; line++) 'line $line'].join('\n'),
        ),
      ]);
      final views = kit.workspace.currentPage.value!;
      final view = views.at(0)!.id;
      bool visible(String text) {
        final shown = tester.getRect(
          find.byWidgetPredicate(
            (widget) => widget is RichText && widget.text.toPlainText() == text,
          ),
        );
        final bounds = tester.getRect(
          find.byWidgetPredicate(
            (widget) => widget is CustomScrollView && widget.controller != null,
          ),
        );
        return shown.top >= bounds.top && shown.bottom <= bounds.bottom;
      }

      views.moveCaret(Caret(view, caretEnd));
      await tester.pumpAndSettle();
      expect(visible('line 59'), isTrue);
      views.moveCaret(Caret(view, 0));
      await tester.pumpAndSettle();
      expect(visible('line 0'), isTrue);
    },
  );

  testWidgets(
    'typing drops a caret target that was held past the end of a Section',
    (tester) async {
      await kit.show(tester, const [TextPart('One')]);
      final views = kit.workspace.currentPage.value!;
      views.moveCaret(Caret(views.at(0)!.id, 10));
      await tester.pumpAndSettle();
      expect(editorOf(tester, 0).caret, (para: 0, offset: 3));
      await typeIn(tester, 'abcdefgh');
      expect(editorOf(tester, 0).caret, (para: 0, offset: 11));
    },
  );

  testWidgets(
    'a caret move drops a caret target that was held past the end of a Section',
    (tester) async {
      await kit.show(tester, const [TextPart('One')]);
      final views = kit.workspace.currentPage.value!;
      final view = views.at(0)!;
      views.moveCaret(Caret(view.id, 10));
      await tester.pumpAndSettle();
      await key(tester, LogicalKeyboardKey.arrowLeft);
      expect(editorOf(tester, 0).caret, (para: 0, offset: 2));
      await kit.workspace.apply(
        mutation(
          BridgeMutationKind.editSection,
          page: kit.page,
          block: view.block,
          edits: [
            BridgeSectionEdit(
              kind: BridgeSectionEditKind.insert,
              at: 3,
              end: 0,
              text: 'abcdefgh',
              style: BridgeTextStyle.paragraph,
              marks: const [],
              level: 0,
            ),
          ],
        ),
      );
      await tester.pumpAndSettle();
      expect(editorOf(tester, 0).caret, (para: 0, offset: 2));
    },
  );

  testWidgets('a Down into a Paragraph not built yet keeps a click that came '
      'after it', (tester) async {
    await kit.show(tester, const [TextPart('one')]);
    final editor = editorOf(tester, 0);
    editor.select((para: 0, offset: 1));
    editor.model.split((para: 0, offset: 1));
    editor.moveLine(1);
    kit.workspace.dropPendingPlacements();
    editor.select((para: 1, offset: 2));
    await tester.pumpAndSettle();
    expect(editorOf(tester, 0).caret, (para: 1, offset: 2));
  });
}
