import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/sidebar.dart';
import 'package:liquid/src/menu.dart' show Menu;
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/workspace/cell_values.dart';
import 'package:liquid/src/workspace/table_cells.dart';
import 'package:liquid/src/workspace/command_center.dart';
import 'package:liquid/src/workspace/document_find.dart';
import 'package:liquid/src/workspace/math_block.dart';
import 'package:liquid/src/workspace/page_view.dart';
import 'package:liquid/src/workspace/section/section_editor.dart';
import 'package:liquid/src/workspace/section/section_model.dart' show edit;

import 'core_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';

void main() {
  _search();

  testWidgets('Initialize Git is disabled while the thread runs', (
    tester,
  ) async {
    final host = FakeAgentHost()..threadList = [threadOf('thread-1')];
    host.session.gitBackend.current = gitStatusOf(repository: false);
    final state = SessionState(host);
    await state.loadStart();
    await state.openThread('thread-1', root: acmeRoot);
    await CoreKit().show(tester, const [], fresh: true, session: state);
    state.thread.status.value = .running;
    await open(tester);
    await typeInto(tester, inside(bar(), find.byType(TextField)), '>git');
    await tap(tester, inBar('Initialize Git'));
    expect(host.session.gitBackend.calls, isNot(contains('init')));
  });
}

Finder bar() => find.byKey(const Key('command center'));

Finder inBar(String text) => inside(bar(), find.text(text));

Future<void> open(WidgetTester tester) async {
  await chord(tester, .metaLeft, .keyK);
  expectOne(bar());
}

void _search() {
  final kit = CoreKit();

  Future<void> type(WidgetTester tester, String text) async {
    await tester.enterText(inside(bar(), find.byType(TextField)), text);
    await tester.pump(const Duration(milliseconds: 300));
    await tester.pumpAndSettle();
  }

  Future<void> enter(WidgetTester tester) async {
    await key(tester, .enter);
  }

  final field = find.byKey(const Key('document find field'));

  final title = find.byWidgetPredicate(
    (w) => w is EditableText && w.controller.text == 'Expenses',
  );

  List<Part> distant(Part first, [String last = 'Refunds']) => [
    first,
    for (var i = 0; i < 80; i++) TextPart('Line $i'),
    TextPart(last),
  ];

  Future<void> startFind(
    WidgetTester tester, [
    String query = 'refunds',
  ]) async {
    await chord(tester, .metaLeft, .keyF);
    await tester.enterText(field, query);
    await tester.pumpAndSettle();
  }

  testWidgets('Page find works directly from the sidebar', (tester) async {
    await kit.show(tester, const [TextPart('Refunds')]);
    await tap(tester, inside(find.byType(Sidebar), find.text('Untitled')));
    await startFind(tester);
    expect(fieldOf(tester, 0).widget.marks, isNotEmpty);
  });

  testWidgets('Page find reaches the word in a mid-paragraph excerpt', (
    tester,
  ) async {
    final text = 'Gingerbread ${'menu ' * 198}Bread today ${'menu ' * 300}';
    await kit.show(tester, [TextPart(text)]);
    await open(tester);
    await type(tester, 'bread');
    expectOne(inside(bar(), find.textContaining('Bread today')));
    await enter(tester);
    final hit = fieldOf(tester, 0).widget.marks.single.range;
    expect(hit.start, text.lastIndexOf('Bread'));
  });

  testWidgets('Page find leaves repeated excerpts unmarked', (tester) async {
    await kit.show(tester, const [TextPart('Bread today\nBread today')]);
    await open(tester);
    await type(tester, 'bread');
    await enter(tester);
    expect(field, findsNothing);
    expect(fieldOf(tester, 0).widget.marks, isEmpty);
  });

  testWidgets(
    'Page find reveals a distant Math result without opening the bar',
    (tester) async {
      await kit.show(tester, distant(const TextPart('Gingerbread'), 'bread'));
      await kit.workspace.apply(
        mutation(.turnIntoMath, page: kit.page, view: kit.views.last.id),
      );
      await tester.pumpAndSettle();
      await open(tester);
      await type(tester, 'bread');
      await enter(tester);
      expectOne(find.byType(MathBlock));
      final rect = tester.getRect(find.byType(MathBlock));
      expect(
        tester.getRect(find.byType(WorkspacePage)).contains(rect.center),
        isTrue,
      );
      expectNone(field);
    },
  );

  testWidgets('Page find Escape leaves a removed origin unfocused', (
    tester,
  ) async {
    await kit.show(tester, const [TextPart('Initial'), TextPart('Refunds')]);
    await place(tester, 0, (para: 0, offset: 2));
    await startFind(tester);
    kit.change(mutation(.removeView, page: kit.page, view: kit.views.first.id));
    await tester.pumpAndSettle();
    await key(tester, .escape);
    expectOne(sectionText('Refunds').hitTestable());
    expect(editorOf(tester, 0).focus.hasFocus, isFalse);
  });

  testWidgets('Page find keeps edits inside a fold visible', (tester) async {
    await kit.show(tester, const [TextPart('Plan\nHidden\nRefunds\nEnd')]);
    final editor = editorOf(tester, 0);
    final model = editor.model;
    model.restyle(1, .folded);
    model.indentTo(2, 1);
    await tester.pumpAndSettle();
    await place(tester, 0, (para: 0, offset: 1));
    await startFind(tester);
    expect(model.hidden[2], isFalse);
    await place(tester, 0, (para: 2, offset: 7));
    await key(tester, .backspace);
    final hiddenBeforeTyping = model.hidden[editor.caret.para];
    await typeIn(tester, 'ed');
    expect(kit.core.sectionsOf(kit.page).single[2], 'Refunded');
    expect(editor.focus.hasFocus, isTrue);
    expect(hiddenBeforeTyping, isFalse);
    expect(model.hidden[editor.caret.para], isFalse);
    await place(tester, 0, (para: 3, offset: 0));
    expect(model.hidden[2], isTrue);
    await startFind(tester, 'refunded');
    await place(tester, 0, (para: 2, offset: 8));
    await tap(tester, find.byKey(const Key('document find close')));
    expect(editor.caret.para, 1);
    expect(model.hidden[2], isTrue);
  });

  testWidgets(
    'Page find Escape reveals the initial Section selection after a long jump',
    (tester) async {
      await kit.show(tester, distant(const TextPart('Initial')));
      final editor = editorOf(tester, 0);
      await place(tester, 0, (para: 0, offset: 3));
      editor.select((para: 0, offset: 2), (para: 0, offset: 5));
      await tester.pumpAndSettle();
      expectOne(sectionText('Initial').hitTestable());
      final was = editor.selection;
      await startFind(tester);
      expectOne(sectionText('Refunds').hitTestable());
      await key(tester, .escape);
      expect(editor.focus.hasFocus, isTrue);
      expect(editor.selection, was);
      expectOne(sectionText('Initial').hitTestable());
    },
  );

  testWidgets('Page find Escape returns to a distant Table title', (
    tester,
  ) async {
    await kit.show(tester, distant(TablePart(expenses)));
    await tap(tester, title);
    final control = tester.widget<EditableText>(title).controller;
    control.selection = const TextSelection.collapsed(offset: 2);
    await startFind(tester);
    expectOne(sectionText('Refunds').hitTestable());
    await key(tester, .escape);
    expectOne(title.hitTestable());
    expect(tester.widget<EditableText>(title).focusNode.hasFocus, isTrue);
    expect(
      tester.widget<EditableText>(title).controller.selection.extentOffset,
      2,
    );
  });

  testWidgets('Page find follows a match moved by an edit', (tester) async {
    await kit.show(tester, const [TextPart('Refunds')]);
    await place(tester, 0, (para: 0, offset: 0));
    await startFind(tester);
    kit.change(
      mutation(
        .editSection,
        page: kit.page,
        block: kit.blockAt(0),
        edits: [edit(.insert, at: 1, text: 'Menu ' * 900)],
      ),
    );
    await tester.pumpAndSettle();
    final line = fieldOf(tester, 0);
    final mark = line.widget.marks.single.range;
    expect(mark.textInside(line.widget.controller.text), 'Refunds');
    expect(
      tester
          .getRect(find.byType(WorkspacePage))
          .contains(line.rectOf(mark)!.center),
      isTrue,
    );
  });

  testWidgets('Page find follows a match pushed down by another block', (
    tester,
  ) async {
    await kit.show(tester, const [TextPart('Plan'), TextPart('Refunds')]);
    await place(tester, 0, (para: 0, offset: 0));
    await startFind(tester);
    expectOne(sectionText('Refunds').hitTestable());
    kit.change(
      mutation(
        .editSection,
        page: kit.page,
        block: kit.blockAt(0),
        edits: [edit(.insert, at: 1, text: 'Menu ' * 900)],
      ),
    );
    await tester.pumpAndSettle();
    expectOne(sectionText('Refunds').hitTestable());
  });

  testWidgets('Page find stays where a person scrolled to', (tester) async {
    await kit.show(tester, [
      TextPart('Menu ' * 2000),
      const TextPart('Refunds'),
    ]);
    await place(tester, 0, (para: 0, offset: 0));
    await startFind(tester);
    final page = tester.getCenter(find.byType(WorkspacePage));
    await tester.sendEventToBinding(
      PointerScrollEvent(position: page, scrollDelta: const Offset(0, -2000)),
    );
    await tester.pumpAndSettle();
    expect(sectionText('Refunds').hitTestable(), findsNothing);
    kit.change(
      mutation(
        .editSection,
        page: kit.page,
        block: kit.blockAt(0),
        edits: [edit(.insert, at: 1, text: 'Plan')],
      ),
    );
    await tester.pumpAndSettle();
    expect(sectionText('Refunds').hitTestable(), findsNothing);
  });

  testWidgets('Page find counts a late Page title', (tester) async {
    await kit.show(tester, const [TextPart('Menu')]);
    await place(tester, 0, (para: 0, offset: 1));
    await startFind(tester);
    kit.core.deferReads(.pages);
    kit.change(mutation(.renamePage, page: kit.page, text: 'Refunds'));
    await tester.pumpAndSettle();
    expect(kit.core.deferred, isNotEmpty);
    kit.core.resumeReads();
    await tester.pumpAndSettle();
    expect(kit.workspace.titleOf(kit.page), 'Refunds');
    expect(tester.widget<DocumentFind>(find.byType(DocumentFind)).matches, 1);
  });

  testWidgets('Page find reveals a folded paragraph only while selected', (
    tester,
  ) async {
    await kit.show(tester, const [TextPart('Plan\nHidden\nRefunds\nEnd')]);
    final model = editorOf(tester, 0).model;
    model.restyle(1, .folded);
    model.indentTo(2, 1);
    await tester.pumpAndSettle();
    expect(model.hidden[2], isTrue);
    await place(tester, 0, (para: 0, offset: 1));
    await open(tester);
    await type(tester, 'refunds');
    await enter(tester);
    expectOne(field);
    expect(fieldOf(tester, 0).widget.marks, isNotEmpty);
    expect(model.hidden[2], isFalse);
    await key(tester, .escape);
    expect(model.hidden[2], isTrue);
  });

  testWidgets('Page find opens a result for a hyphenated query', (
    tester,
  ) async {
    await kit.show(tester, const [TextPart('Fresh bread today')]);
    await open(tester);
    await type(tester, 'fresh-bread');
    expectOne(inside(bar(), find.textContaining('bread today')));
    await enter(tester);
    expectOne(field);
    expect(fieldOf(tester, 0).widget.marks, isNotEmpty);
  });

  testWidgets('Page find opens the excerpt, passing an earlier substring', (
    tester,
  ) async {
    await kit.show(tester, [TextPart('GingerBread\n${'Menus\n' * 90}Bread')]);
    await open(tester);
    await type(tester, 'bread');
    expectOne(inside(bar(), find.textContaining('Bread')));
    await enter(tester);
    final line = fieldOf(tester, 0);
    final hit = line.widget.marks.single.range;
    expect(hit.start, line.widget.controller.text.lastIndexOf('Bread'));
  });

  testWidgets(
    'Page find returns to the code caret on Escape after a distant hit',
    (tester) async {
      await kit.show(tester, distant(const CodePart('initial')));
      final code = find.byKey(const Key('code'));
      await tap(tester, code);
      final focus = primaryFocus!;
      for (var attempt = 0; attempt < 2; attempt++) {
        await startFind(tester);
        expectOne(sectionText('Refunds').hitTestable());
        await key(tester, .escape);
        expect(primaryFocus, focus);
        expectOne(code.hitTestable());
      }
    },
  );

  testWidgets('Page find includes a block added during the first read', (
    tester,
  ) async {
    await kit.show(tester, const [TextPart('Plan')]);
    await place(tester, 0, (para: 0, offset: 1));
    kit.core.deferReads(.pageText);
    await chord(tester, .metaLeft, .keyF);
    await tester.enterText(field, 'refunds');
    expect(kit.core.deferred, isNotEmpty);
    kit.change(
      mutation(
        .addSection,
        page: kit.page,
        after: kit.views.first.id,
        text: 'Refunds',
      ),
    );
    kit.core.resumeReads();
    await tester.pumpAndSettle();
    expectOne(sectionText('Refunds'));
    expect(fieldOf(tester, 1).widget.marks, isNotEmpty);
  });

  testWidgets('Page find respects a later click during a pending read', (
    tester,
  ) async {
    await kit.show(tester, [TextPart('Plan\n${'Line\n' * 100}Refunds')]);
    await place(tester, 0, (para: 0, offset: 1));
    kit.core.deferReads(.pageText);
    await chord(tester, .metaLeft, .keyF);
    await tester.enterText(field, 'refunds');
    expect(kit.core.deferred, isNotEmpty);
    await tap(tester, keyed('page-title'));
    kit.core.resumeReads();
    await tester.pumpAndSettle();
    expectOne(keyed('page-title').hitTestable());
  });

  testWidgets('Page find counts across blocks and returns to the editor', (
    tester,
  ) async {
    await kit.show(tester, const [
      TextPart('Bread for lunch'),
      CodePart('bread'),
    ]);
    await place(tester, 0, (para: 0, offset: 3));
    await chord(tester, .metaLeft, .keyF);
    expect(tester.widget<TextField>(field).focusNode!.hasFocus, isTrue);
    tester.testTextInput.enterText('bread');
    await tester.pumpAndSettle();
    expect(fieldOf(tester, 0).widget.marks, isNotEmpty);
    await pressDone(tester);
    expect(fieldOf(tester, 0).widget.marks, isEmpty);
    await tester.sendKeyDownEvent(.shiftLeft);
    await pressDone(tester);
    await tester.sendKeyUpEvent(.shiftLeft);
    expect(fieldOf(tester, 0).widget.marks, isNotEmpty);
    final code = kit.core.viewsOf(kit.page).last;
    await kit.workspace.apply(
      mutation(.editText, page: kit.page, block: code.block, text: 'bread '),
    );
    await tester.pumpAndSettle();
    expect(tester.widget<DocumentFind>(find.byType(DocumentFind)).matches, 3);
    await key(tester, .escape);
    expectNone(field);
    expect(editorOf(tester, 0).focus.hasFocus, isTrue);
    expect(editorOf(tester, 0).caret, (para: 0, offset: 3));
    expectOne(sectionText('Bread for lunch'));
  });

  testWidgets('Page find reaches the title of a Table below the viewport', (
    tester,
  ) async {
    await kit.show(tester, [TextPart('One line\n' * 100), TablePart(expenses)]);
    await place(tester, 0, (para: 0, offset: 2));
    await startFind(tester, 'expenses');
    expectOne(title.hitTestable());
    final span = tester.state<EditableTextState>(title).buildTextSpan();
    var marked = false;
    span.visitChildren((child) {
      marked |= child.style?.backgroundColor != null;
      return true;
    });
    expect(marked, isTrue);
  });

  testWidgets('an excerpt around a match opens at that line', (tester) async {
    await kit.show(tester, [
      TextPart('${'Shopping list\n' * 90}Fresh bread today'),
    ]);
    await open(tester);
    await type(tester, 'bread');
    expectOne(inside(bar(), find.textContaining('bread today')));
    await enter(tester);
    final line = fieldOf(tester, 0);
    final range = line.widget.marks.single.range;
    expect(range.textInside(line.widget.controller.text), 'bread');
    expect(
      tester
          .getRect(find.byType(WorkspacePage))
          .contains(line.rectOf(range)!.center),
      isTrue,
    );
  });

  testWidgets('a renamed hit cannot open the wrong Page', (tester) async {
    await kit.show(tester, const [TextPart('Home')]);
    final state = kit.workspace;
    final area = state.open.value!.area;
    final old = newId();
    final next = newId();
    await state.apply(
      mutation(.createPage, area: area, id: old, text: 'Budget'),
    );
    await state.readPages(area);
    await open(tester);
    await type(tester, 'budget');
    expectOne(inBar('Budget'));
    kit.change(mutation(.renamePage, page: old, text: 'Archive'));
    kit.change(mutation(.createPage, area: area, id: next, text: 'Budget'));
    await state.readPages(area);
    await tester.pump(const Duration(seconds: 1));
    await tester.pumpAndSettle();
    expect(state.titleOf(old), 'Archive');
    expect(state.titleOf(next), 'Budget');
    await tap(tester, inBar('Budget'));
    expect(state.open.value?.page, next);
  });

  testWidgets('late Page results keep the chosen thread', (tester) async {
    final host = FakeAgentHost()
      ..threadList = [
        threadOf('one', title: 'Plans one'),
        threadOf('two', title: 'Plans two'),
      ];
    final state = SessionState(host);
    await state.loadStart();
    await kit.show(tester, const [TextPart('Plans here')], session: state);
    kit.core.deferReads(.search);
    await open(tester);
    await tester.enterText(inside(bar(), find.byType(TextField)), 'plans');
    await tester.pump(const Duration(milliseconds: 300));
    await keyAndPump(tester, .arrowDown);
    kit.core.resumeReads();
    await tester.pumpAndSettle();
    expectOne(inBar('Plans here'));
    await enter(tester);
    expect(host.calls, contains('open two'));
  });

  testWidgets('losing a choice gives time to see its replacement', (
    tester,
  ) async {
    await kit.show(tester, const [TextPart('Plan')]);
    final names = ValueNotifier(['One', 'Two']);
    addTearDown(names.dispose);
    final opened = <String>[];
    await pumpApp(
      tester,
      Scaffold(
        body: ValueListenableBuilder(
          valueListenable: names,
          builder: (_, listed, _) => CommandCenter(
            state: kit.workspace,
            onClose: () {},
            onNewPage: () {},
            onSettings: () {},
            onAutomations: () {},
            actions: () => [
              for (final name in listed)
                CommandItem(
                  group: 'Actions',
                  label: name,
                  icon: Icons.search,
                  run: () async => opened.add(name),
                ),
            ],
          ),
        ),
      ),
    );
    await type(tester, '>');
    await key(tester, .arrowDown);
    names.value = ['One', 'Three'];
    await tester.pump();
    await enter(tester);
    expect(opened, isEmpty);
    await tester.pump(const Duration(seconds: 1));
    await enter(tester);
    expect(opened, ['One']);
  });

  testWidgets('failed search surfaces the refusal', (tester) async {
    await kit.show(tester, const [TextPart('Plan')]);
    await open(tester);
    kit.core.refuseNextQuery = .search;
    await type(tester, 'missingword');
    expectOne(inside(bar(), find.textContaining('refused')));
  });

  testWidgets('a plain search finds commands by name', (tester) async {
    await kit.show(tester, const [TextPart('Plan')]);
    await open(tester);
    await type(tester, 'settings');
    expectOne(inBar('Settings'));
    for (final query in ['theme', 'Change theme']) {
      await type(tester, query);
      expectOne(inside(find.byType(Menu), find.text('Change theme')));
    }
  });

  testWidgets('a thread is found by its title under Threads, and ⏎ opens it', (
    tester,
  ) async {
    final host = FakeAgentHost()
      ..threadList = [
        threadOf('one', title: 'Fix login'),
        threadOf('two', title: 'Add tests'),
      ];
    final state = SessionState(host);
    await state.loadStart();
    await kit.show(tester, [const TextPart('Hello')], session: state);
    await open(tester);
    await type(tester, 'log');
    expectOne(inBar('Threads'));
    expectOne(inBar('Fix login'));
    expectNone(inBar('Add tests'));
    await enter(tester);
    expectNone(bar());
    expect(host.calls, contains('open one'));
    expect(kit.workspace.open.value, isNull);
  });

  Future<void> releaseReads(WidgetTester tester) async {
    for (var round = 0; round < 4; round++) {
      await tester.pump();
      for (final read in [...kit.core.deferred!]) {
        if (!read.isCompleted) read.complete();
      }
    }
    kit.core.deferredKinds = {};
    await tester.pumpAndSettle();
  }

  testWidgets('search drops a deleted row while it is open', (tester) async {
    await kit.show(tester, [TablePart(expenses)]);
    await open(tester);
    await type(tester, 'electric');
    expectOne(inBar('Row in Expenses'));
    kit.change(mutation(.removeRow, block: kit.blockAt(0), row: kit.id('r2')));
    await tester.pumpAndSettle();
    expectNone(inBar('Row in Expenses'));
  });

  testWidgets('row search formats Date fields and leaves matching text alone', (
    tester,
  ) async {
    const day = '2026-10-30';
    const title = 'Meter 🧮 $day 2026\u2063-10-30';
    await kit.show(tester, [
      TablePart([expenseRow('r1', title, day, 'home', 96, false)]),
    ]);
    await open(tester);
    await type(tester, 'meter');
    final shown = shownDay(day, daysLocale(tester.element(bar())));
    expectOne(inside(bar(), find.textContaining('$title, $shown')));
  });

  testWidgets(
    'a Table row is found as a Row in its Table; ⏎ opens the Table on it',
    (tester) async {
      await kit.show(tester, [TablePart(expenses)]);
      final table = kit.core.tables.single.id;
      await open(tester);
      await type(tester, 'electric');
      expectOne(inBar('Row in Expenses'));
      await enter(tester);
      expectNone(bar());
      expect(kit.workspace.open.value?.table, table);
      expect(kit.workspace.open.value?.row, kit.id('r2'));
    },
  );

  testWidgets('/ lists the Blocks, and ⏎ adds one to the Page', (tester) async {
    await kit.show(tester, [const TextPart('Plan')]);
    await open(tester);
    await type(tester, '/');
    expect(
      inside(bar(), find.textContaining('Add to ')),
      findsOneWidget,
      reason: 'one heading over all the new Blocks',
    );
    await type(tester, '/message');
    expectOne(inBar('Conversation'));
    await type(tester, '/white');
    expectOne(inBar('Whiteboard'));
    expectNone(inBar('Text'));
    await enter(tester);
    final added = kit.applied(.addWhiteboardBlock).single;
    expect(
      (added.page, added.after),
      (kit.page, kit.core.viewsOf(kit.page).first.id),
    );
  });

  Future<void> textHitStillOpening(WidgetTester tester) async {
    await kit.show(tester, const [TextPart('Plans')]);
    final area = kit.workspace.open.value!.area;
    await kit.workspace.apply(mutation(.createPage, area: area, text: ''));
    await kit.workspace.readPages(area);
    final other = kit.workspace
        .pages(area)
        .value
        .firstWhere((page) => page.id != kit.page);
    await kit.workspace.apply(
      mutation(.addSection, page: other.id, text: 'Book the flat in Alfama'),
    );
    kit.core.deferReads(.views);
    await open(tester);
    await type(tester, 'alfa');
    await keyAndPump(tester, .enter);
  }

  testWidgets(
    'a click on the Page title while a text hit is still opening its Page cancels the hit',
    (tester) async {
      await textHitStillOpening(tester);
      await tapAndPump(tester, find.byKey(const Key('page-title')));
      for (final release in [...kit.core.deferred!]) {
        release.complete();
      }
      await tester.pumpAndSettle();
      expect(
        tester
            .stateList<SectionEditorState>(find.byType(SectionEditor))
            .where((editor) => editor.focus.hasFocus),
        isEmpty,
      );
    },
  );

  for (final delayed in [false, true]) {
    testWidgets(
      'reselecting a row hit ${delayed ? "during" : "after"} loading selects the cell without editing it',
      (tester) async {
        await kit.show(tester, [TablePart(expenses)]);
        if (delayed) kit.core.deferReads(.rows);
        for (var attempt = 0; attempt < 2; attempt++) {
          await open(tester);
          await type(tester, 'electric');
          await enter(tester);
        }
        if (delayed) await releaseReads(tester);
        final editor = find.byKey(const Key('cell editor'));
        expectNone(editor);
        await enter(tester);
        expectOne(inside(editor, find.text('Electricity')));
      },
    );
  }

  testWidgets('a click elsewhere forgets the Row a hit was opening', (
    tester,
  ) async {
    await kit.show(tester, [TablePart(expenses)]);
    kit.core.deferReads(.rows);
    await open(tester);
    await type(tester, 'electric');
    await enter(tester);
    final name = find.byKey(const Key('table page name'));
    await tester.tap(name);
    kit.workspace.dropPendingPlacements();
    await tester.pump();
    await releaseReads(tester);
    expect(tester.widget<TextField>(name).focusNode!.hasFocus, isTrue);
  });
}
