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

  Future<void> showAt(WidgetTester tester, String text, int offset) async {
    await kit.show(tester, [TextPart(text)]);
    await place(tester, 0, (para: 0, offset: offset));
  }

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
    await letArrive(tester, acknowledged);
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
    await letArrive(tester, gate);
    expect(shown(), 'Our Plan');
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
    await letArrive(tester, gate);
    expect(sections(), [
      ['Plans'],
    ]);
    final model = editorOf(tester, 0).model;
    expect(model.paras.single.text, 'Plans');
    expect(
      model.covered((para: 0, offset: 0), (para: 0, offset: 4), .bold),
      isFalse,
    );
    for (var time = 0; time < 2; time++) {
      editorOf(tester, 0)
        ..select((para: 0, offset: 0), (para: 0, offset: 4))
        ..clearMarks();
      await tester.pumpAndSettle();
    }
    await tester.pump(readBackPause);
    elsewhere(edit(.insert, at: 1, text: 'Our '));
    await tester.pumpAndSettle();
    expect(editorOf(tester, 0).model.paras.single.text, 'Our Plans');
  });

  testWidgets('a click below a focused Section that is still saving types into '
      'a new paragraph', (tester) async {
    await showAt(tester, 'Hello', 5);
    final gate = kit.core.gate = Completer<void>();
    kit.core.gatedKinds = {.editSection};
    await typeIn(tester, ' world');
    await tapAndPump(tester, find.byKey(const Key('page-tail')));
    await typeIn(tester, '!');
    await letArrive(tester, gate);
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
    await letArrive(tester, saving);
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

  testWidgets('Save in the link dialog and in the Edit link dialog opened from '
      'the hover card returns focus to the Section', (tester) async {
    await kit.show(tester, const [TextPart('Read the plan')]);
    await tapAndPump(tester, find.byKey(const Key('page-title')));
    editorOf(tester, 0).focus.requestFocus();
    editorOf(tester, 0).select((para: 0, offset: 9), (para: 0, offset: 13));
    await tester.pump();
    await chord(tester, .meta, .keyK);
    await tester.enterText(find.byKey(const Key('link address')), 'plan.dev');
    kit.workspace.dropPendingPlacements();
    await tap(tester, find.text('Add link').last);
    expectNone(find.byKey(const Key('link address')));
    expect(editorOf(tester, 0).focus.hasFocus, isTrue);
    await tapAndPump(tester, find.byKey(const Key('page-title')));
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
      await letArrive(tester, kit.core.gate!);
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
      await letArrive(tester, kit.core.gate!);
      expect(editorOf(tester, 1).focus.hasFocus, isFalse);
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
    await keyAndPump(tester, .arrowDown);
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
    await letArrive(tester, kit.core.gate!);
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
