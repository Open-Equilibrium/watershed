import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/section.dart';
import 'package:liquid/src/workspace/formula_field.dart';
import 'package:liquid/src/workspace/page_views.dart';
import 'package:liquid/src/workspace/section/section_model.dart';
import 'package:liquid/src/workspace/section_block.dart';

import 'core_kit.dart';
import 'focus_kit.dart';

void main() {
  final kit = CoreKit(statusBar: true);

  Future<void> showAt(
    WidgetTester tester,
    String text,
    int offset, {
    int para = 0,
  }) async {
    await kit.show(tester, [TextPart(text)]);
    await place(tester, 0, (para: para, offset: offset));
  }

  Finder outlineDashes() => find.byWidgetPredicate(
    (widget) => '${widget.key}'.contains('outline dash'),
  );

  Finder outlineHeadings() => find.byWidgetPredicate(
    (widget) => '${widget.key}'.contains('outline heading'),
  );

  List<List<String>> sections() => kit.core.sectionsOf(kit.page);

  testWidgets('--- breaks a Section and ⌫ at its start joins it again', (
    tester,
  ) async {
    await kit.show(tester, const [TextPart('Plan\nIdeas')]);
    await place(tester, 0, (para: 0, offset: 4));
    await key(tester, .enter);
    await typeIn(tester, '---');
    await key(tester, .enter);
    expect(sections(), [
      ['Plan'],
      ['Ideas'],
    ]);
    expectOne(find.byKey(const Key('section-divider')));
    expect(editorOf(tester, 1).focus.hasFocus, isTrue);
    expect(editorOf(tester, 1).caret, (para: 0, offset: 0));

    await key(tester, .backspace);
    expect(sections(), [
      ['Plan', 'Ideas'],
    ]);
    expect(editorOf(tester, 0).caret, (para: 1, offset: 0));
    await typeIn(tester, 'New ');
    expect(sections(), [
      ['Plan', 'New Ideas'],
    ]);
  });

  void elsewhere(BridgeSectionEdit edit) => kit.change(
    mutation(
      .editSection,
      page: kit.page,
      block: kit.blockAt(0),
      edits: [edit],
    ),
  );

  testWidgets('a paragraph takes the indent it was given elsewhere', (
    tester,
  ) async {
    await kit.show(tester, const [TextPart('Plan\nIdeas')]);
    elsewhere(edit(.indent, at: 5, level: 2));
    await tester.pumpAndSettle();
    expect(editorOf(tester, 0).model.paras[1].indent, 2);
  });

  testWidgets('a selection in one of several paragraphs added since the '
      'Section was opened takes a link', (tester) async {
    await kit.show(tester, const [TextPart('Plan')]);
    await place(tester, 0, (para: 0, offset: 4));
    for (final line in ['One', 'Two']) {
      await key(tester, .enter);
      await typeIn(tester, line);
    }
    editorOf(tester, 0).select((para: 2, offset: 0), (para: 2, offset: 3));
    await tester.pump();
    await chord(tester, .meta, .keyK);
    await tester.enterText(find.byKey(const Key('link address')), 'plan.dev');
    await tap(tester, find.text('Add link').last);
    final added = editorOf(tester, 0).model.paras[2];
    expect(added.marksAt(0)[BridgeMarkKind.link]?.url, 'https://plan.dev');
    expect(added.text, 'Two');
  });

  testWidgets('a change from elsewhere that arrives while typed text is being '
      'written shows once the write is done', (tester) async {
    await kit.show(tester, const [TextPart('Plan')]);
    await place(tester, 0, (para: 0, offset: 4));
    String shown() => editorOf(tester, 0).model.paras.single.text;
    final acknowledged = kit.core.ackGate = Completer<void>();
    await typeIn(tester, 's');
    elsewhere(edit(.insert, at: 1, text: 'Our '));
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
    final gate = kit.core.gate = Completer<void>();
    kit.core
      ..gatedKinds = {.editSection}
      ..refuseNext = 1;
    await typeIn(tester, 's');
    elsewhere(edit(.insert, at: 1, text: 'Our '));
    await tester.pumpAndSettle();
    expect(shown(), 'Plans');
    gate.complete();
    await tester.pumpAndSettle();
    expect(shown(), 'Our Plan');
  });

  testWidgets('letters typed while a formatting change that changes nothing is '
      'being written stay, and nothing is told', (tester) async {
    await kit.show(tester, const [TextPart('Plan')]);
    await place(tester, 0, (para: 0, offset: 0));
    final told = <String>[];
    kit.workspace.notify = (level, text, {undo, open, openLabel, until}) =>
        told.add(text);
    for (var time = 0; time < 2; time++) {
      final gate = kit.core.gate = Completer<void>();
      kit.core.gatedKinds = {.editSection};
      editorOf(tester, 0)
        ..select((para: 0, offset: 0), (para: 0, offset: 4))
        ..clearMarks()
        ..select((para: 0, offset: 4 + time));
      await typeIn(tester, 's');
      gate.complete();
      await tester.pumpAndSettle();
    }
    expect(sections(), [
      ['Planss'],
    ]);
    expect(told, isEmpty);
    elsewhere(edit(.insert, at: 1, text: 'Our '));
    await tester.pumpAndSettle();
    expect(editorOf(tester, 0).model.paras.single.text, 'Our Planss');
  });

  testWidgets('letters typed while a formatting change is refused stay', (
    tester,
  ) async {
    await kit.show(tester, const [TextPart('Plan')]);
    await place(tester, 0, (para: 0, offset: 0));
    final gate = kit.core.gate = Completer<void>();
    kit.core
      ..gatedKinds = {.editSection}
      ..refuseNext = 1;
    editorOf(tester, 0)
      ..select((para: 0, offset: 0), (para: 0, offset: 4))
      ..toggle(.bold)
      ..select((para: 0, offset: 4));
    await typeIn(tester, 's');
    gate.complete();
    await tester.pumpAndSettle();
    expect(sections(), [
      ['Plans'],
    ]);
    final model = editorOf(tester, 0).model;
    expect(model.paras.single.text, 'Plans');
    expect(
      model.covered((para: 0, offset: 0), (para: 0, offset: 4), .bold),
      isFalse,
    );
  });

  testWidgets('a click while the Section above is read still joins into it', (
    tester,
  ) async {
    await kit.show(tester, const [TextPart('Intro'), TextPart('Below')]);
    await place(tester, 1, (para: 0, offset: 0));
    kit.core.deferReads(.section);
    await key(tester, .backspace);
    await tester.tap(find.byKey(const Key('page-title')));
    await tester.pump();
    kit.core.resumeReads();
    await tester.pumpAndSettle();
    expect(kit.applied(.joinSection), hasLength(1));
  });

  testWidgets('a click below a focused Section that is still saving types into '
      'a new paragraph', (tester) async {
    await showAt(tester, 'Hello', 5);
    final gate = kit.core.gate = Completer<void>();
    kit.core.gatedKinds = {.editSection};
    await typeIn(tester, ' world');
    await tester.tap(find.byKey(const Key('page-tail')));
    await tester.pump();
    await typeIn(tester, '!');
    gate.complete();
    await tester.pumpAndSettle();
    expect(sections(), [
      ['Hello world', '!'],
    ]);
  });

  testWidgets(
    '↓ in the title waits for the Section window, then lands on that Section',
    (tester) async {
      await kit.show(tester, [
        const CodePart('x = 1'),
        for (var board = 0; board < 120; board++) const WhiteboardPart(),
        const TextPart('Hello'),
      ]);
      await tester.pump(const Duration(seconds: 2));
      final section = kit.core.viewsOf(kit.page)[121].id;
      final views = PageViews(kit.workspace, kit.page);
      addTearDown(views.dispose);
      await views.viewAt(0);
      expect(views.floorOf(kit.core.viewsOf(kit.page).first.id), isNotNull);
      views.caretAfter(-1, sectionFirst: true);
      expect(views.caret.value, isNull);
      await views.viewAt(121);
      expect(views.caret.value?.view, section);
      expect(views.textFrom(0, 1)?.id, section);
    },
  );

  testWidgets('⏎ in the title over 100 Whiteboards moves to the new Section', (
    tester,
  ) async {
    await kit.show(tester, [
      for (var board = 0; board < 100; board++) const WhiteboardPart(),
    ]);
    await tester.tap(find.byKey(const Key('page-title')));
    await key(tester, .enter);
    expect(
      kit.workspace.currentPage.value!.lastFocused,
      kit.core.viewsOf(kit.page)[100].id,
    );
    await tester.pumpAndSettle();
  });

  testWidgets('⌫ below a Table joins nothing', (tester) async {
    await kit.show(tester, [
      const TextPart('Above'),
      TablePart(expenses),
      const TextPart('Below'),
    ]);
    await place(tester, 1, (para: 0, offset: 0));
    await key(tester, .backspace);
    expect(kit.applied(.joinSection), isEmpty);
  });

  testWidgets('a click below the Blocks while arranging adds nothing', (
    tester,
  ) async {
    await kit.show(tester, const [TextPart('Hello')]);
    await tap(tester, find.byKey(const Key('arrange')));
    await tap(tester, find.byKey(const Key('page-tail')));
    expect(sections(), [
      ['Hello'],
    ]);
    expect(kit.core.viewsOf(kit.page), hasLength(1));
  });

  testWidgets('a space right after = closes the formula and keeps a plain =', (
    tester,
  ) async {
    await showAt(tester, 'Spent ', 6);
    await typeIn(tester, '=');
    await key(tester, .space);
    await tester.pumpAndSettle();
    expect(sections(), [
      ['Spent = '],
    ]);
  });

  testWidgets('a paragraph added below an unshown Section waits for its text '
      'to be saved', (tester) async {
    await kit.show(tester, const [TextPart('Hello')]);
    final views = PageViews(kit.workspace, kit.page);
    addTearDown(views.dispose);
    await views.viewAt(0);
    final saving = Completer<void>();
    views.trackWrites(kit.blockAt(0), saving.future);
    views.caretAfter(0);
    await tester.pumpAndSettle();
    expect(sections(), [
      ['Hello'],
    ]);
    saving.complete();
    await tester.pumpAndSettle();
    expect(sections(), [
      ['Hello', ''],
    ]);
  });

  testWidgets('a click below a Section that is still loading adds the '
      'paragraph once it has loaded', (tester) async {
    await kit.show(tester, const [
      TextPart('Hello'),
    ], before: () => kit.core.deferReads(.section));
    final views = kit.workspace.currentPage.value!;
    views.caretAfter(views.count! - 1);
    kit.core.resumeReads();
    await tester.pumpAndSettle();
    expect(sections(), [
      ['Hello', ''],
    ]);
    await tap(tester, find.byKey(const Key('page-tail')));
    expect(sections(), [
      ['Hello', ''],
    ]);
  });

  testWidgets('a formula whose references load after input came shows no '
      'popover', (tester) async {
    await kit.show(tester, const [TextPart('Spent ')]);
    await place(tester, 0, (para: 0, offset: 6));
    kit.core.deferReads(.tables);
    await typeIn(tester, '=');
    kit.workspace.dropPendingPlacements();
    kit.core.resumeReads();
    await tester.pumpAndSettle();
    expectNone(find.byType(FormulaField));
  });

  testWidgets('the inline calculation command opens a formula', (tester) async {
    await showAt(tester, '', 0);
    await typeIn(tester, '/');
    await typeIn(tester, 'inline');
    await key(tester, .enter);
    expectOne(find.byType(FormulaField));
    await key(tester, .escape);
    await tester.pumpAndSettle();
    expect(editorOf(tester, 0).focus.hasFocus, isTrue);
    await typeIn(tester, '/');
    await typeIn(tester, 'inline');
    await key(tester, .enter);
    await tap(tester, find.byKey(const Key('page-title')));
    expect(FocusManager.instance.primaryFocus?.debugLabel, 'Page title');
  });

  testWidgets('Save in the link dialog and in the Edit link dialog opened from '
      'the hover card returns focus to the Section', (tester) async {
    await kit.show(tester, const [TextPart('Read the plan')]);
    await tester.tap(find.byKey(const Key('page-title')));
    await tester.pump();
    editorOf(tester, 0).focus.requestFocus();
    editorOf(tester, 0).select((para: 0, offset: 9), (para: 0, offset: 13));
    await tester.pump();
    await chord(tester, .meta, .keyK);
    await tester.enterText(find.byKey(const Key('link address')), 'plan.dev');
    kit.workspace.dropPendingPlacements();
    await tap(tester, find.text('Add link').last);
    expectNone(find.byKey(const Key('link address')));
    expect(editorOf(tester, 0).focus.hasFocus, isTrue);
    await tester.tap(find.byKey(const Key('page-title')));
    await tester.pump();
    final mouse = await tester.createGesture(kind: .mouse);
    await mouse.addPointer(location: .zero);
    final linked = fieldOf(
      tester,
      0,
    ).rectOf(const TextRange(start: 11, end: 12))!;
    await mouse.moveTo(linked.center);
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

  testWidgets('a click on a value edits its formula, which replaces the chip', (
    tester,
  ) async {
    await kit.show(tester, const [TextPart('Spent ')]);
    await place(tester, 0, (para: 0, offset: 6));
    await typeIn(tester, '=');
    tester.testTextInput.updateEditingValue(
      const TextEditingValue(text: '1+2', selection: .collapsed(offset: 3)),
    );
    await tester.pumpAndSettle();
    await key(tester, .enter);
    expect(sections(), [
      ['Spent 3'],
    ]);

    final value = fieldOf(tester, 0).rectOf(const TextRange(start: 6, end: 7))!;
    await tester.tapAt(value.centerLeft + const Offset(2, 0));
    await tester.pumpAndSettle();
    expectOne(find.byType(FormulaField));
    tester.testTextInput.updateEditingValue(
      const TextEditingValue(text: '1+2*2', selection: .collapsed(offset: 5)),
    );
    await tester.pumpAndSettle();
    kit.core.deferReads(.section);
    await key(tester, .enter);
    kit.workspace.dropPendingPlacements();
    editorOf(tester, 0).select((para: 0, offset: 0));
    kit.core.resumeReads();
    await tester.pumpAndSettle();
    expect(editorOf(tester, 0).caret, (para: 0, offset: 0));
    expect(sections(), [
      ['Spent 5'],
    ]);
  });

  testWidgets(
    'a Section with three headings shows an outline a click follows',
    (tester) async {
      await kit.show(tester, const [TextPart('Plan\nDays\nFood\nRest')]);
      final model = editorOf(tester, 0).model;
      model.restyle(0, .heading1);
      model.restyle(1, .heading2);
      await tester.pump();
      expectNone(outlineDashes());
      model.restyle(2, .heading3);
      await tester.pump();
      expect(outlineDashes(), findsNWidgets(3));
      final mouse = await tester.createGesture(kind: .mouse);
      await mouse.addPointer(location: .zero);
      addTearDown(mouse.removePointer);
      await mouse.moveTo(tester.getCenter(outlineDashes().first));
      await tester.pumpAndSettle();
      expect(outlineHeadings(), findsNWidgets(3));
      await tap(tester, outlineHeadings().at(2));
      expect(editorOf(tester, 0).caret, (para: 2, offset: 0));
    },
  );

  testWidgets(
    '↓ in the title, then a click into a Table while the new Section is saving, moves no caret',
    (tester) async {
      await kit.show(tester, [TablePart(expenses)]);
      await tester.tap(find.byKey(const Key('page-title')));
      kit.core.gate = Completer<void>();
      kit.core.gatedKinds = {.addSection};
      await key(tester, .arrowDown);
      await tester.sendKeyEvent(.enter);
      await tester.tap(
        kit.inTable(
          find.byKey(ValueKey('cell ${kit.id('r1')} ${kit.id('name')}')),
        ),
      );
      kit.core.gate!.complete();
      await tester.pumpAndSettle();
      expect(sections(), [
        [''],
      ]);
      expect(editorOf(tester, 0).focus.hasFocus, isFalse);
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
      await key(tester, .enter);
      await typeIn(tester, '---');
      kit.core.gate = Completer<void>();
      kit.core.gatedKinds = {.breakSection};
      await key(tester, .enter);
      await tester.tap(
        kit.inTable(
          find.byKey(ValueKey('cell ${kit.id('r1')} ${kit.id('name')}')),
        ),
      );
      kit.core.gate!.complete();
      await tester.pumpAndSettle();
      expect(editorOf(tester, 1).focus.hasFocus, isFalse);
    },
  );

  testWidgets('typing reads nothing back and makes few Actions, and a change '
      'from elsewhere shows at once', (tester) async {
    await showAt(tester, 'Plan', 4);
    int reads() =>
        kit.core.asked.where((query) => query.kind == .section).length;
    strike(tester, 's');
    await tester.pump();
    elsewhere(edit(.insert, at: 1, text: 'Our '));
    await tester.pumpAndSettle();
    expect(editorOf(tester, 0).model.paras.single.text, 'Our Plans');
    final before = reads();
    for (final letter in ' for Rome in May'.split('')) {
      strike(tester, letter);
      await tester.pump(readBackPause ~/ 2);
    }
    expect(reads(), before);
    expect(kit.core.entries().first.actions.length, lessThan(8));
  });

  testWidgets(
    'a title ↓ onto a Section below uneven Blocks reveals and focuses it',
    (tester) async {
      final rows = TablePart([
        for (var number = 1; number <= 15; number++) namedRow(number),
      ]);
      await kit.show(tester, [
        for (var table = 0; table < 40; table++)
          const TablePart([], fields: []),
        for (var table = 0; table < 40; table++) rows,
        const TextPart('Hello'),
        for (var table = 0; table < 20; table++) rows,
      ]);
      await tester.tap(find.byKey(const Key('page-title')));
      await key(tester, .arrowDown);
      expect(editorOf(tester, 0).focus.hasFocus, isTrue);
    },
  );

  testWidgets('typing drops a caret target held past the end of a Section', (
    tester,
  ) async {
    await kit.show(tester, const [TextPart('One')]);
    final views = kit.workspace.currentPage.value!;
    views.moveCaret(Caret(views.at(0)!.id, 10));
    await tester.pumpAndSettle();
    await typeIn(tester, 'abcdefgh');
    expect(editorOf(tester, 0).caret, (para: 0, offset: 11));
    views.moveCaret(Caret(views.at(0)!.id, 20));
    await tester.pumpAndSettle();
    await key(tester, .arrowLeft);
    elsewhere(edit(.insert, at: 11, text: 'abcdefghij'));
    await tester.pumpAndSettle();
    expect(editorOf(tester, 0).caret, (para: 0, offset: 10));
  });

  testWidgets('↑ from a Block enters the Section above at its end', (
    tester,
  ) async {
    await kit.show(tester, const [TextPart('One'), CodePart('x = 1')]);
    await tester.tap(find.byKey(const Key('page-title')));
    await key(tester, .enter);
    await key(tester, .arrowDown);
    expect(editorOf(tester, 0).focus.hasFocus, isFalse);
    await key(tester, .arrowUp);
    expect(editorOf(tester, 0).caret, (para: 0, offset: 3));
  });

  testWidgets('↓ enters a loading Code Block until a click drops it', (
    tester,
  ) async {
    await kit.show(
      tester,
      const [CodePart('x = 1')],
      before: () => kit.core.deferReads(.code),
      settle: false,
    );
    await tester.tap(find.byKey(const Key('page-title')));
    await tester.sendKeyEvent(.arrowDown);
    await tester.pump();
    kit.workspace.dropPendingPlacements();
    kit.core.resumeReads();
    await tester.pumpAndSettle();
    expect(kit.core.viewsOf(kit.page), hasLength(1));
    final code = linesIn(tester, find.byKey(const Key('code')));
    expect(code.widget.focusNode.hasFocus, isFalse);
  });

  testWidgets('a click drops a ↓ that still waits for the view list', (
    tester,
  ) async {
    await kit.show(tester, [
      TablePart(expenses),
      for (var board = 0; board < 119; board++) const WhiteboardPart(),
    ]);
    await tester.tap(find.byKey(const Key('page-title')));
    kit.core.deferReads(.views);
    await key(tester, .arrowDown);
    kit.workspace.dropPendingPlacements();
    kit.core.resumeReads();
    await tester.pumpAndSettle();
    expect(kit.applied(.addSection), isEmpty);
  });

  testWidgets('⏎ in the title enters the Section it adds', (tester) async {
    await kit.show(tester, const [WhiteboardPart()]);
    await tester.tap(find.byKey(const Key('page-title')));
    await key(tester, .enter);
    expect(editorOf(tester, 0).focus.hasFocus, isTrue);
  });

  testWidgets('the Command Center drops the caret move of a saving split', (
    tester,
  ) async {
    await showAt(tester, 'Plan\nIdeas', 4);
    await key(tester, .enter);
    await typeIn(tester, '---');
    kit.core.gate = Completer<void>();
    kit.core.gatedKinds = {.breakSection};
    await key(tester, .enter);
    await chord(tester, .metaLeft, .keyK);
    kit.core.gate!.complete();
    await tester.pumpAndSettle();
    expect(editorOf(tester, 1).focus.hasFocus, isFalse);
  });

  testWidgets('a Down into a Paragraph not built yet keeps a click that came '
      'after it', (tester) async {
    await kit.show(tester, const [TextPart('one')]);
    final editor = editorOf(tester, 0);
    editor.select((para: 0, offset: 1));
    editor.model.split((para: 0, offset: 1));
    await tester.sendKeyEvent(.arrowDown);
    kit.workspace.dropPendingPlacements();
    editor.select((para: 1, offset: 2));
    await tester.pumpAndSettle();
    expect(editorOf(tester, 0).caret, (para: 1, offset: 2));
  });
}
