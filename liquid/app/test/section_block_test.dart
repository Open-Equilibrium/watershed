import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/sidebar.dart';
import 'package:liquid/src/rust/api/section.dart';
import 'package:liquid/src/workspace/cell_pickers.dart';
import 'package:liquid/src/workspace/formula_field.dart';
import 'package:liquid/src/theme/theme.dart';
import 'package:liquid/src/workspace/page_view.dart';
import 'package:liquid/src/workspace/page_views.dart';
import 'package:liquid/src/workspace/paste.dart';
import 'package:liquid/src/workspace/section/page_outline.dart';
import 'package:liquid/src/workspace/section/section_model.dart';
import 'package:liquid/src/workspace/section/section_editor.dart';
import 'package:liquid/src/workspace/section_block.dart';

import 'core_kit.dart';
import 'focus_kit.dart';

void main() {
  final kit = CoreKit(statusBar: true);

  Future<void> showAt(WidgetTester tester, String text, int offset) async {
    await kit.show(tester, [TextPart(text)]);
    await place(tester, 0, (para: 0, offset: offset));
  }

  void elsewhere(BridgeSectionEdit edit) => kit.change(
    mutation(
      .editSection,
      page: kit.page,
      block: kit.blockAt(0),
      edits: [edit],
    ),
  );

  int outlineReads() => kit.core.asked.where((q) => q.kind == .outline).length;

  Finder outlineDashes() => find.byWidgetPredicate(
    (widget) => '${widget.key}'.contains('outline dash'),
  );

  Future<void> outlined(WidgetTester tester) async {
    await tester.pumpAndSettle();
    await tester.pump(readBackPause);
    await tester.pumpAndSettle();
  }

  List<List<String>> sections() => kit.core.sectionsOf(kit.page);

  testWidgets('mention boundaries leave ordinary prose intact', (tester) async {
    await showAt(tester, 'meet ', 5);
    for (final word in ['@ school', '@today.', 'https://a.org/b,@today']) {
      await typeIn(tester, word);
      await key(tester, .enter);
    }
    expect(sections().single, [
      'meet @ school',
      '@today.',
      'https://a.org/b,@today',
      '',
    ]);
    await typeIn(tester, '(@today');
    await key(tester, .enter);
    expect(sections().single.last, '(\uFFFC');
  });

  testWidgets('a typed day after punctuation becomes a date', (tester) async {
    await showAt(tester, 'Plan.', 5);
    await typeIn(tester, '@3.1.2027');
    await key(tester, .enter);
    expect(sections().single.single, 'Plan.\uFFFC');
  });

  testWidgets('a callout consumes one separator', (tester) async {
    await showAt(tester, '', 0);
    for (final part in ['> ', '[!tip]', ' ', ' text']) {
      await typeIn(tester, part);
    }
    expect(sections().single.single, ' text');
  });

  Future<String> transfer(WidgetTester tester, {bool blocks = false}) async {
    final (read, write) = (readClipboard, writeClipboard);
    addTearDown(() {
      readClipboard = read;
      writeClipboard = write;
    });
    var clip = '';
    writeClipboard = (text) async => clip = text;
    readClipboard = () async => Pasted(text: clip);
    await chord(tester, .meta, blocks ? .keyC : .keyX);
    return clip;
  }

  for (final blocks in [false, true]) {
    testWidgets(
      'a mention survives ${blocks ? "Block copy" : "text cut"} and paste',
      (tester) async {
        await kit.show(tester, const [
          TextPart('Due '),
          CodePart('x'),
          TextPart('Later'),
        ]);
        await place(tester, 0, (para: 0, offset: 4));
        await typeIn(tester, '@2027-01-01');
        await key(tester, .enter);
        final editor = editorOf(tester, 0);
        if (blocks) {
          await chord(tester, .shiftLeft, .arrowDown);
        } else {
          editor.select((para: 0, offset: 0), editor.caret);
        }
        final clip = await transfer(tester, blocks: blocks);
        expect(clip, startsWith('Due 2027-01-01'));
        if (blocks) {
          await key(tester, .escape);
        } else {
          expect(kit.texts, isNot(contains('Due \uFFFC')));
        }
        final destination = blocks ? 1 : 0;
        await place(tester, destination, (para: 0, offset: 0));
        await chord(tester, .meta, .keyV);
        expect(
          editorOf(
            tester,
            destination,
          ).model.paras.first.marksAt(4)[BridgeMarkKind.mention]?.url,
          'date:2027-01-01',
        );
      },
    );
  }

  testWidgets('a day in Page text is chosen by keyboard', (tester) async {
    await showAt(tester, 'Due ', 4);
    await typeIn(tester, '@next fri');
    expectOne(find.text('Next Friday'));
    await key(tester, .tab);
    expect(sections().single.single, 'Due \uFFFC');
    await key(tester, .backspace);
    expect(sections().single.single, 'Due ');
    await typeIn(tester, '@');
    await key(tester, .escape);
    await typeIn(tester, 'today');
    expectNone(find.text('Choose a day…'));
    await key(tester, .enter);
    expect(sections().single, ['Due @today', '']);
  });

  testWidgets(
    'the day picker replaces the typed word and reopens at the caret',
    (tester) async {
      await showAt(tester, 'On ', 3);
      await typeIn(tester, '@');
      await key(tester, .arrowDown);
      await key(tester, .arrowDown);
      await key(tester, .enter);
      final picker = find.byType(DatePicker);
      expectOne(picker);
      await key(tester, .arrowDown);
      await key(tester, .enter);
      expect(sections().single.single, 'On \uFFFC');
      await chord(tester, .control, .enter);
      expectOne(find.text('Change date…'));
      await key(tester, .arrowDown);
      await key(tester, .enter);
      expectOne(picker);
      await tap(tester, inside(picker, find.text('Clear')));
      expect(sections().single.single, 'On ');
    },
    variant: TargetPlatformVariant.only(TargetPlatform.macOS),
  );

  testWidgets('a Page mention follows a rename and a deletion', (tester) async {
    await showAt(tester, 'See ', 4);
    final state = kit.workspace;
    final area = state.open.value!.area;
    await state.apply(mutation(.createPage, area: area, text: 'Price list'));
    await state.readPages(area);
    final page = state
        .pages(area)
        .value
        .firstWhere((p) => p.title == 'Price list')
        .id;
    await typeIn(tester, '@price li');
    await key(tester, .enter);
    expect(sections().single.single, 'See \uFFFC');
    await state.apply(mutation(.renamePage, page: page, text: 'Costs'));
    await tester.pumpAndSettle();
    expectOne(
      find.descendant(
        of: find.byType(SectionBlock),
        matching: find.text('Costs'),
      ),
    );
    final editor = editorOf(tester, 0);
    editor.select((para: 0, offset: 0), editor.caret);
    expect((await transfer(tester)).trim(), 'See Costs');
    await chord(tester, .meta, .keyV);
    expect(
      editor.model.paras.first.marksAt(4)[BridgeMarkKind.mention]?.url,
      'page:$page',
    );
    await state.apply(mutation(.deletePage, page: page));
    await tester.pumpAndSettle();
    expectOne(find.text('Deleted Page'));
  });

  testWidgets('the Page outline crosses a Table by keyboard', (tester) async {
    await kit.show(tester, [
      const TextPart('Plan\nDays'),
      TablePart(expenses),
      const TextPart('Food'),
    ]);
    editorOf(tester, 0).model.restyle(0, .heading1);
    editorOf(tester, 0).model.restyle(1, .heading2);
    editorOf(tester, 1).model.restyle(0, .heading3);
    await outlined(tester);
    expect(outlineDashes(), findsNWidgets(3));
    await place(tester, 0, (para: 0, offset: 2));
    Future<void> open() async {
      await tester.sendKeyDownEvent(LogicalKeyboardKey.metaLeft);
      await chord(tester, .shift, .keyO);
      await tester.sendKeyUpEvent(LogicalKeyboardKey.metaLeft);
    }

    await open();
    expectOne(find.bySemanticsLabel('Heading level 3, Food'));
    await key(tester, .escape);
    expect(editorOf(tester, 0).focus.hasFocus, isTrue);
    expect(editorOf(tester, 0).caret, (para: 0, offset: 2));
    await open();
    await key(tester, .arrowDown);
    await key(tester, .arrowDown);
    await key(tester, .enter);
    expect(editorOf(tester, 1).focus.hasFocus, isTrue);

    final food = find.bySemanticsLabel('Heading level 3, Food');
    await tap(tester, inside(find.byType(Sidebar), find.text('Untitled')));
    await open();
    expectOne(food);
    await key(tester, .escape);
    expectNone(food);
    final dashes = Focus.of(tester.element(outlineDashes().first)).parent!;
    dashes.requestFocus();
    await tester.pumpAndSettle();
    expectOne(food);
    await key(tester, .escape);
    expectNone(food);
    expect(dashes.hasPrimaryFocus, isTrue);
  }, variant: TargetPlatformVariant.only(.macOS));

  testWidgets('on a narrow Page the menu and search reach a folded heading', (
    tester,
  ) async {
    await kit.show(tester, const [
      TextPart('Plan\nDays\nHidden\nRefunds\nEnd'),
    ]);
    final editor = editorOf(tester, 0);
    final model = editor.model;
    model.restyle(0, .heading1);
    model.restyle(1, .heading2);
    model.restyle(2, .folded);
    model.indentTo(3, 1);
    model.restyle(3, .heading3);
    await tester.binding.setSurfaceSize(const Size(850, 700));
    await outlined(tester);
    expectNone(outlineDashes());
    await tap(tester, find.byKey(const Key('page menu')));
    await tap(tester, find.text('Outline'));
    await tap(tester, find.text('Refunds'));
    expect(model.hidden[3], isFalse);
    expect(editor.caret, (para: 3, offset: 0));
    elsewhere(edit(.splice, at: 6, text: 'New '));
    await outlined(tester);
    await chord(tester, .metaLeft, .keyK);
    final bar = find.byKey(const Key('command center'));
    await typeInto(tester, inside(bar, find.byType(TextField)), 'day');
    await tester.pumpAndSettle();
    await tap(tester, inside(bar, find.text('New Days')).first);
    expect(editor.caret, (para: 1, offset: 0));
  });

  testWidgets(
    'only top headings get dashes past thirty, and search reaches the last Section',
    (tester) async {
      await kit.show(tester, [
        const TextPart('Plan', .heading1),
        for (var i = 0; i < 100; i++) TextPart('Day $i', .heading2),
        const TextPart('Afterword', .heading3),
      ]);
      final blocks = kit.core.followed.where((one) => one.kind == .block);
      expect(blocks.length, lessThan(50));
      expectOne(outlineDashes());
      final edge = tester.getCenter(outlineDashes());
      await chord(tester, .metaLeft, .keyK);
      final bar = find.byKey(const Key('command center'));
      await typeInto(tester, inside(bar, find.byType(TextField)), 'afterw');
      await tester.pumpAndSettle();
      expectOne(inside(bar, find.text('Heading')));
      await key(tester, .enter);
      final focused = tester
          .stateList<SectionEditorState>(find.byType(SectionEditor))
          .singleWhere((editor) => editor.focus.hasFocus);
      expect(focused.model.paras.single.text, 'Afterword');
      expect(tester.getCenter(outlineDashes()), edge);
    },
  );

  testWidgets('the Outline names the heading being read while scrolling', (
    tester,
  ) async {
    await kit.show(tester, [
      TextPart(
        [
          'Plan',
          'Days',
          for (var i = 0; i < 60; i++) 'Details',
          'Food',
        ].join('\n'),
      ),
    ]);
    final model = editorOf(tester, 0).model;
    for (final i in [0, 1, 62]) {
      model.restyle(i, .heading1);
    }
    await outlined(tester);
    expectOne(find.bySemanticsLabel('Outline, Plan'));
    Scrollable.of(tester.element(section(0))).position.jumpTo(500);
    await tester.pumpAndSettle();
    expectOne(find.bySemanticsLabel('Outline, Days'));
    final outline = kit.workspace.currentPage.value!.outline;
    for (final h in outline.headings.skip(1).toList()) {
      outline.jump(h);
      await tester.pumpAndSettle();
      expectOne(find.bySemanticsLabel('Outline, ${h.title}'));
    }
    Scrollable.of(tester.element(section(0))).position.jumpTo(0);
    await tester.pumpAndSettle();
    expectOne(find.bySemanticsLabel('Outline, Plan'));
  });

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

  const headings = [
    TextPart('Plan', .heading1),
    TextPart('Days', .heading2),
    TextPart('Food', .heading3),
  ];

  testWidgets('the Outline waits for a third heading before reading changes', (
    tester,
  ) async {
    await kit.show(tester, const [TextPart('Plan', .heading1)]);
    expect(outlineReads(), 0);
    elsewhere(edit(.splice, at: 1, text: 'My '));
    await outlined(tester);
    expect(outlineReads(), 0);
  });

  testWidgets('closed Pages and older versions never read the Outline', (
    tester,
  ) async {
    await kit.show(tester, headings);
    final before = outlineReads();
    for (final closed in [true, false]) {
      await tester.pumpWidget(
        MaterialApp(
          theme: liquidTheme(.light),
          home: Material(
            child: WorkspacePage(
              key: ValueKey(closed),
              state: kit.workspace,
              open: kit.workspace.open.value!,
              closed: closed,
              version: !closed,
            ),
          ),
        ),
      );
      await outlined(tester);
    }
    expect(outlineReads(), before);
  });

  testWidgets('a narrow Outline waits for its shortcut and opens up to date', (
    tester,
  ) async {
    await kit.show(tester, headings);
    await tester.binding.setSurfaceSize(const Size(850, 700));
    await tester.pumpAndSettle();
    final before = outlineReads();
    elsewhere(edit(.splice, at: 1, text: 'My '));
    await outlined(tester);
    expect(outlineReads(), before);
    await tester.sendKeyDownEvent(LogicalKeyboardKey.metaLeft);
    await chord(tester, .shift, .keyO);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.metaLeft);
    await tester.pumpAndSettle();
    expectOne(find.bySemanticsLabel('Heading level 1, My Plan'));
    expect(outlineReads(), before + 1);
  }, variant: TargetPlatformVariant.only(.macOS));

  testWidgets('a visible Outline keeps up during continuous changes', (
    tester,
  ) async {
    await kit.show(tester, headings);
    final before = outlineReads();
    for (var i = 0; i < 6; i++) {
      elsewhere(edit(.splice, at: 1, text: 'A'));
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 220));
    }
    expect(outlineReads(), before + 1);
    await outlined(tester);
    expectOne(find.bySemanticsLabel('Outline, AAAAAAPlan'));
  });

  testWidgets('a lost Outline target does not pin the current heading', (
    tester,
  ) async {
    await kit.show(tester, [...headings, const TextPart('End', .heading1)]);
    final views = kit.workspace.currentPage.value!;
    final outline = views.outline;
    final gone = outline.headings.last;
    kit.change(mutation(.removeView, page: kit.page, view: gone.view));
    await tester.pumpAndSettle();
    expect(views.indexOf(gone.view), isNull);
    outline.jump(gone);
    await tester.pumpAndSettle();
    outline.readAt(0, Offset.zero);
    expectOne(find.bySemanticsLabel('Outline, Plan'));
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

  testWidgets('⌘K adds a link to selected text and otherwise searches, also '
      'in a link', (tester) async {
    await showAt(tester, 'Read the plan', 9);
    final editor = editorOf(tester, 0);
    editor.select((para: 0, offset: 9), (para: 0, offset: 13));
    editor.paste('https://plan.dev');
    editor.place((para: 0, offset: 11));
    await tester.pump();
    await chord(tester, .meta, .keyK);
    expectNone(find.byKey(const Key('link address')));
    expectOne(find.byKey(const Key('command center')));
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
