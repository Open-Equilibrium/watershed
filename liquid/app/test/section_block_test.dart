import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/section.dart';
import 'package:liquid/src/workspace/formula_field.dart';
import 'package:liquid/src/workspace/page_views.dart';
import 'package:liquid/src/workspace/section/section_editor.dart';
import 'package:liquid/src/workspace/section/section_model.dart';
import 'package:liquid/src/workspace/section/section_paragraph.dart';
import 'package:liquid/src/workspace/section_block.dart';

import 'core_kit.dart';
import 'focus_kit.dart';
import 'mac_input.dart';

void main() {
  final kit = CoreKit(statusBar: true);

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

  int reads() => kit.core.asked.where((query) => query.kind == .section).length;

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

  testWidgets('a stretch of typing makes few Actions of many keys', (
    tester,
  ) async {
    await kit.show(tester, const [TextPart('Plan')]);
    await place(tester, 0, (para: 0, offset: 4));
    const typed = ' with forty keys that are typed in one go';
    for (final letter in typed.split('')) {
      strike(tester, letter);
      await tester.pump(const Duration(milliseconds: 100));
    }
    await tester.pump(readBackPause);
    expect(editorOf(tester, 0).model.paras.single.text, 'Plan$typed');
    expect(kit.core.entries().first.actions.length, lessThan(8));
    expect(sections(), [
      ['Plan$typed'],
    ]);
    await kit.core.bridge.undo();
    expect(sections(), [
      ['Plan'],
    ]);
  });

  testWidgets('typing reads the Section back once it is written, not while', (
    tester,
  ) async {
    await kit.show(tester, const [TextPart('Plan')]);
    await place(tester, 0, (para: 0, offset: 4));
    final gate = kit.core.gate = Completer<void>();
    kit.core.gatedKinds = {.editSection};
    final before = reads();
    await typeIn(tester, 's');
    await typeIn(tester, '!');
    expect(reads(), before);
    gate.complete();
    await tester.pumpAndSettle();
    await tester.pump(readBackPause);
    expect(sections(), [
      ['Plans!'],
    ]);
    expect(reads(), before + 1);
  });

  void elsewhere(BridgeSectionEdit edit) => kit.change(
    mutation(
      .editSection,
      page: kit.page,
      block: kit.blockAt(0),
      edits: [edit],
    ),
  );

  testWidgets('a change from elsewhere right after a key shows without waiting '
      'for the pause', (tester) async {
    await kit.show(tester, const [TextPart('Plan')]);
    await place(tester, 0, (para: 0, offset: 4));
    final before = reads();
    strike(tester, 's');
    await tester.pump();
    elsewhere(edit(.insert, at: 1, text: 'Our '));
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
    elsewhere(edit(.indent, at: 5, level: 2));
    await tester.pumpAndSettle();
    expect(indents(tester), [0, 2]);
  });

  testWidgets('Undo after ⇥ gives a paragraph its indent back', (tester) async {
    await kit.show(tester, const [TextPart('Plan\nIdeas', .bullet)]);
    List<int> kept() => [
      for (final para
          in kit.core
              .ask(.section, page: kit.page, block: kit.blockAt(0))
              .section)
        para.indent,
    ];
    await place(tester, 0, (para: 1, offset: 0));
    await key(tester, .tab);
    expect(indents(tester), [0, 1]);
    expect(kept(), [0, 1]);
    await kit.workspace.undo();
    await tester.pumpAndSettle();
    expect(indents(tester), [0, 0]);
    expect(kept(), [0, 0]);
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
  });

  testWidgets('a composition cancelled on a blank Page adds no Section', (
    tester,
  ) async {
    await kit.show(tester, const []);
    await tester.tap(find.byType(SectionEditor));
    await tester.pump();
    final mac = macOf(tester)..hear();
    await mac.compose('に');
    await mac.compose('');
    await mac.confirm();
    await tester.pumpAndSettle();
    expect(kit.core.viewsOf(kit.page), isEmpty);
    mac.hear();
    await mac.compose('に');
    await mac.confirm();
    await tester.pumpAndSettle();
    expect(kit.core.viewsOf(kit.page), hasLength(1));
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

  testWidgets('a Page keeps the heights of its Blocks as one value and reads '
      'them back at once', (tester) async {
    await kit.show(tester, [
      for (var index = 0; index < 6; index++) TextPart('Plan $index'),
    ]);
    await tester.pump(const Duration(seconds: 2));
    Iterable<String> heights(String call) => kit.core
        .called(call)
        .map((args) => args['key'] as String)
        .where((key) => key.startsWith('flow height'));
    expect(heights('remember').toSet(), hasLength(1));

    final shown = kit.workspace.currentPage.value!;
    final views = [for (var at = 0; at < 6; at++) shown.at(at)!.id];
    kit.core.calls.clear();
    final again = PageViews(kit.workspace, kit.page);
    addTearDown(again.dispose);
    await tester.runAsync(() => again.viewAt(0));
    expect(heights('remembered'), hasLength(1));
    for (final view in views) {
      expect(again.floorOf(view), shown.floorOf(view)!.roundToDouble());
    }
  });

  testWidgets('⏎ in the title of a Page with only Tables starts a Section', (
    tester,
  ) async {
    await kit.show(tester, const [TablePart([])]);
    await tester.tap(find.byKey(const Key('page-title')));
    await key(tester, .enter);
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
      kit.core.gate = Completer<void>();
      kit.core.gatedKinds = {.addSection};
      await tester.sendKeyEvent(.enter);
      await tester.sendKeyEvent(.enter);
      kit.core.gate!.complete();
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
      expect(kit.core.viewsOf(kit.page), hasLength(1));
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
    kit.core.deferReads(.section);
    await key(tester, .backspace);
    await tester.tap(find.byKey(const Key('page-title')));
    await tester.pump();
    for (final read in [...kit.core.deferred!]) {
      read.complete();
    }
    await tester.pumpAndSettle();
    expect(kit.applied(.joinSection), hasLength(1));
  });

  testWidgets(
    'a click below a Section whose last paragraph is empty only moves the caret there',
    (tester) async {
      await kit.show(tester, const [TextPart('Hello')]);
      await place(tester, 0, (para: 0, offset: 5));
      await key(tester, .enter);
      await tap(tester, find.byKey(const Key('page-tail')));
      expect(kit.core.viewsOf(kit.page), hasLength(1));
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
      kit.core.gate = Completer<void>();
      kit.core.gatedKinds = {.editSection};
      await typeIn(tester, ' world');
      await tester.tap(find.byKey(const Key('page-tail')));
      kit.core.gate!.complete();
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
      kit.core.gate = Completer<void>();
      kit.core.gatedKinds = {.editSection};
      await tester.tap(find.byKey(const Key('page-tail')));
      await typeIn(tester, 'Next');
      kit.core.gate!.complete();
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
    kit.core.refuse = 'read-only';
    await tap(tester, find.byKey(const Key('page-tail')));
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    '↓ in the title of a long Page moves into its first Section, not to a new one at the end',
    (tester) async {
      await kit.show(tester, [
        for (var board = 0; board < 120; board++) const WhiteboardPart(),
        const TextPart('Hello'),
      ]);
      await tester.tap(find.byKey(const Key('page-title')));
      await key(tester, .arrowDown);
      await tester.pumpAndSettle();
      expect(sections(), [
        ['Hello'],
      ]);
      expect(kit.core.viewsOf(kit.page), hasLength(121));
    },
  );

  testWidgets(
    '↓ in the title waits for the Section window, then lands on that Section',
    (tester) async {
      await kit.show(tester, [
        const CodePart('x = 1'),
        for (var board = 0; board < 120; board++) const WhiteboardPart(),
        const TextPart('Hello'),
      ]);
      final section = kit.core.viewsOf(kit.page)[121].id;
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
      expect(views.caret.value?.view, kit.core.viewsOf(kit.page).single.id);
      expect(kit.core.viewsOf(kit.page), hasLength(1));
    },
  );

  testWidgets(
    '↓ in the title, then a click into a Table before its reads finish, starts no Section and moves nothing',
    (tester) async {
      await kit.show(tester, [
        TablePart(expenses),
        for (var board = 0; board < 119; board++) const WhiteboardPart(),
      ]);
      await tester.tap(find.byKey(const Key('page-title')));
      final scroll = find.byType(CustomScrollView).last;
      final top = tester.widget<CustomScrollView>(scroll).controller!.offset;
      kit.core.deferReads(.views);
      await key(tester, .arrowDown);
      await tap(
        tester,
        kit.inTable(
          find.byKey(ValueKey('cell ${kit.id('r1')} ${kit.id('name')}')),
        ),
      );
      kit.core.resumeReads();
      await tester.pumpAndSettle();
      expect(kit.applied(.addSection), isEmpty);
      expect(kit.core.viewsOf(kit.page), hasLength(120));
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
    expect(kit.core.viewsOf(kit.page), hasLength(1));
  });

  testWidgets('the caret is as tall as the text and centred on its glyphs', (
    tester,
  ) async {
    await kit.show(tester, const [TextPart('Hello')]);
    final field = fieldOf(tester, 0);
    final size = paragraphMetrics(.paragraph).$1;
    final caret = field.rectAt(5)!;
    final glyph = field.rectOf(const TextRange(start: 4, end: 5))!;
    expect(caret.height, closeTo(size, 1));
    expect((caret.center.dy - glyph.center.dy).abs(), lessThanOrEqualTo(1));
  });

  testWidgets(
    '↓ in the title moves into the first Section after a click cancelled an earlier ↓ from the title',
    (tester) async {
      await kit.show(tester, [
        TablePart(expenses),
        for (var board = 0; board < 119; board++) const WhiteboardPart(),
        const TextPart('Hello'),
      ]);
      await tester.tap(find.byKey(const Key('page-title')));
      kit.core.deferReads(.views);
      await key(tester, .arrowDown);
      await tester.tap(
        kit.inTable(
          find.byKey(ValueKey('cell ${kit.id('r1')} ${kit.id('name')}')),
        ),
      );
      await tester.tap(find.byKey(const Key('page-title')));
      await key(tester, .arrowDown);
      kit.core.resumeReads();
      await tester.pumpAndSettle();
      expect(FocusManager.instance.primaryFocus?.debugLabel, 'Section');
    },
  );

  testWidgets('arrows leave a Section for the Block next to it', (
    tester,
  ) async {
    await kit.show(tester, const [TextPart('One'), CodePart('x = 1')]);
    await tester.tap(find.byKey(const Key('page-title')));
    await key(tester, .enter);
    expect(editorOf(tester, 0).focus.hasFocus, isTrue);
    await key(tester, .arrowDown);
    expect(editorOf(tester, 0).focus.hasFocus, isFalse);
    await key(tester, .arrowUp);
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
    await key(tester, .space);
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
    await key(tester, .escape);
    await tester.pumpAndSettle();
    expectNone(find.byType(FormulaField));
    expect(editorOf(tester, 0).focus.hasFocus, isTrue);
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

  testWidgets(
    'a formula whose value loads after a click came keeps that click',
    (tester) async {
      await kit.show(tester, const [TextPart('Spent ')]);
      await place(tester, 0, (para: 0, offset: 6));
      await typeIn(tester, '=');
      tester.testTextInput.updateEditingValue(
        const TextEditingValue(text: '1+2', selection: .collapsed(offset: 3)),
      );
      await tester.pumpAndSettle();
      kit.core.deferReads(.section);
      await key(tester, .enter);
      kit.workspace.dropPendingPlacements();
      editorOf(tester, 0).select((para: 0, offset: 0));
      kit.core.resumeReads();
      await tester.pumpAndSettle();
      expect(editorOf(tester, 0).caret, (para: 0, offset: 0));
    },
  );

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
    await key(tester, .enter);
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
    'a click below a Section whose typed text is still saving adds the paragraph after that text, while the Section is off screen',
    (tester) async {
      await kit.show(tester, [
        for (var board = 0; board < 120; board++) const WhiteboardPart(),
        const TextPart('Hello'),
      ]);
      final scroll = find.byType(CustomScrollView).last;
      for (var drag = 0; drag < 3; drag++) {
        await tester.drag(scroll, const Offset(0, -30000));
        await tester.pumpAndSettle();
      }
      await place(tester, 0, (para: 0, offset: 5));
      kit.core.gate = Completer<void>();
      kit.core.gatedKinds = {.editSection};
      await typeIn(tester, ' world');
      for (var drag = 0; drag < 3; drag++) {
        await tester.drag(scroll, const Offset(0, 30000));
        await tester.pumpAndSettle();
      }
      expectNone(find.byType(SectionEditor));
      final views = kit.workspace.currentPage.value!;
      views.caretAfter(views.count! - 1);
      await tester.pumpAndSettle();
      kit.core.gate!.complete();
      await tester.pumpAndSettle();
      expect(sections(), [
        ['Hello world', ''],
      ]);
    },
  );

  testWidgets(
    '⏎ in the title of a long Page with only Whiteboards enters the new Section once the view list shows it',
    (tester) async {
      await kit.show(tester, [
        for (var board = 0; board < 120; board++) const WhiteboardPart(),
      ]);
      await tester.tap(find.byKey(const Key('page-title')));
      kit.core.gate = Completer<void>();
      kit.core.gatedKinds = {.addSection};
      await key(tester, .enter);
      kit.core.deferReads(.views);
      kit.core.gate!.complete();
      await tester.pumpAndSettle();
      expect(sections(), [
        [''],
      ]);
      kit.core.resumeReads();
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
      kit.core.gate = Completer<void>();
      kit.core.gatedKinds = {.addSection};
      await key(tester, .arrowDown);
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
    'a newer navigation cancels an older one still saving its Section',
    (tester) async {
      await kit.show(tester, const [TextPart('Hello'), TablePart([])]);
      final views = PageViews(kit.workspace, kit.page);
      addTearDown(views.dispose);
      await views.viewAt(0);
      final hello = kit.core.viewsOf(kit.page)[0].id;
      kit.core.gate = Completer<void>();
      kit.core.gatedKinds = {.addSection};
      views.caretAfter(1);
      views.caretAfter(-1, sectionFirst: true);
      expect(views.caret.value?.view, hello);
      kit.core.gate!.complete();
      await tester.pumpAndSettle();
      expect(views.caret.value?.view, hello);
    },
  );

  testWidgets(
    '⏎ in the title of a Page with exactly 100 Whiteboards moves the caret into the new Section',
    (tester) async {
      await kit.show(tester, [
        for (var board = 0; board < 100; board++) const WhiteboardPart(),
      ]);
      await tester.tap(find.byKey(const Key('page-title')));
      await key(tester, .enter);
      expect(
        kit.workspace.currentPage.value!.lastFocused,
        kit.core.viewsOf(kit.page)[100].id,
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
        before: () => kit.core.deferReads(.code),
        settle: false,
      );
      await tester.tap(find.byKey(const Key('page-title')));
      await tester.sendKeyEvent(.arrowDown);
      await tester.pump();
      await tester.tap(
        kit.inTable(
          find.byKey(ValueKey('cell ${kit.id('r1')} ${kit.id('name')}')),
        ),
      );
      kit.workspace.dropPendingPlacements();
      kit.core.resumeReads();
      await tester.pumpAndSettle();
      expect(
        linesIn(
          tester,
          find.byKey(const Key('code')),
        ).widget.focusNode.hasFocus,
        isFalse,
      );
    },
  );

  testWidgets(
    'a click below a mounted Section whose editor is still loading adds the paragraph once the Section has loaded',
    (tester) async {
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
      expect(editorOf(tester, 0).caret, (para: 1, offset: 0));
    },
  );

  testWidgets(
    'a click below a focused Section whose typed text is still saving types into the new paragraph',
    (tester) async {
      await kit.show(tester, const [TextPart('Hello')]);
      await place(tester, 0, (para: 0, offset: 5));
      kit.core.gate = Completer<void>();
      kit.core.gatedKinds = {.editSection};
      await typeIn(tester, ' world');
      final views = kit.workspace.currentPage.value!;
      views.caretAfter(views.count! - 1);
      await tester.pump();
      await typeIn(tester, '!');
      kit.core.gate!.complete();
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

  testWidgets(
    'a Section split whose write is still saving cancels its caret move when the Command Center takes the keyboard',
    (tester) async {
      await kit.show(tester, const [TextPart('Plan\nIdeas')]);
      await place(tester, 0, (para: 0, offset: 4));
      await key(tester, .enter);
      await typeIn(tester, '---');
      kit.core.gate = Completer<void>();
      kit.core.gatedKinds = {.breakSection};
      await key(tester, .enter);
      await chord(tester, .metaLeft, .keyK);
      kit.core.gate!.complete();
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

  testWidgets(
    'a caret target past the end of a loaded Section lands at its end',
    (tester) async {
      await kit.show(tester, const [TextPart('Hello')]);
      final views = kit.workspace.currentPage.value!;
      views.moveCaret(Caret(kit.core.viewsOf(kit.page)[0].id, 99));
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
      await key(tester, .arrowLeft);
      expect(editorOf(tester, 0).caret, (para: 0, offset: 2));
      await kit.workspace.apply(
        mutation(
          .editSection,
          page: kit.page,
          block: view.block,
          edits: [
            BridgeSectionEdit(
              kind: .insert,
              at: 3,
              end: 0,
              text: 'abcdefgh',
              style: .paragraph,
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
    await tester.sendKeyEvent(.arrowDown);
    kit.workspace.dropPendingPlacements();
    editor.select((para: 1, offset: 2));
    await tester.pumpAndSettle();
    expect(editorOf(tester, 0).caret, (para: 1, offset: 2));
  });
}
