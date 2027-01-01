import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/menu.dart' show Menu;
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/workspace/command_center.dart';
import 'package:liquid/src/workspace/section/section_editor.dart';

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
    expectOne(find.text('1/2'));
    await pressDone(tester);
    expectOne(find.text('2/2'));
    await tester.sendKeyDownEvent(.shiftLeft);
    await pressDone(tester);
    await tester.sendKeyUpEvent(.shiftLeft);
    expectOne(find.text('1/2'));
    final code = kit.core.viewsOf(kit.page).last;
    await kit.workspace.apply(
      mutation(.editText, page: kit.page, block: code.block, text: 'bread '),
    );
    await tester.pumpAndSettle();
    expectOne(find.text('1/3'));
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
    await chord(tester, .metaLeft, .keyF);
    await tester.enterText(field, 'expenses');
    await tester.pumpAndSettle();
    expectOne(find.text('1/1'));
    final title = find.byWidgetPredicate(
      (w) => w is EditableText && w.controller.text == 'Expenses',
    );
    expectOne(title.hitTestable());
    final span = tester.state<EditableTextState>(title).buildTextSpan();
    expect(
      span
          .getSpanForPosition(const TextPosition(offset: 1))!
          .style
          ?.backgroundColor,
      isNotNull,
    );
  });

  testWidgets('an excerpt around a match opens at that line', (tester) async {
    await kit.show(tester, [
      TextPart('${'Shopping list\n' * 90}Fresh bread today'),
    ]);
    await open(tester);
    await type(tester, 'bread');
    expectOne(inBar('Fresh bread today'));
    await enter(tester);
    expectOne(find.text('1/1'));
    final line = fieldOf(tester, 0);
    final range = line.widget.marks.single.range;
    expect(range.textInside(line.widget.controller.text), 'bread');
    expect(line.rectOf(range)!.center.dy, inInclusiveRange(0, 900));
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
