import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/automation.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/rust/api/section.dart';
import 'package:liquid/src/workspace/history_ways.dart' show RestoreDialog;
import 'package:liquid/src/workspace/host_names.dart';
import 'package:liquid/src/workspace/section/section_model.dart';

import 'automations_test.dart' show addAutomation;
import 'core_kit.dart';
import 'core_workspace.dart' show canEdit;
import 'focus_kit.dart';
import 'row_agents_kit.dart';

Finder inHistory(Finder finder) => inside(keyed('history'), finder);

extension on CoreKit {
  Future<void> budget(WidgetTester tester, List<Part> parts) async {
    await show(tester, parts);
    change(mutation(.renamePage, page: page, text: 'Budget'));
    later();
  }

  void later([Duration time = const Duration(seconds: 10)]) => core.pass(time);

  Future<void> twoVersions(WidgetTester tester) async {
    await show(tester, const [TextPart('May')]);
    later(const Duration(minutes: 10));
    change(
      mutation(
        .editSection,
        page: page,
        block: blockAt(0),
        edits: [edit(.splice, at: 1, end: 4, text: 'October')],
      ),
    );
  }

  void write(BridgeSectionEdit edit) {
    change(
      mutation(.editSection, page: page, block: blockAt(0), edits: [edit]),
    );
    later();
  }

  void styleTwice() {
    write(edit(.style, at: 0, style: .heading1));
    write(edit(.style, at: 0, style: .heading2));
  }

  Iterable<Object?> get reverted =>
      core.called('revert').map((args) => args['actions']);

  Iterable<(Object?, Object?, Object?)> get purged => core
      .called('purge')
      .map((args) => (args['page'], args['table'], args['source']));
}

const textEdited = 'Edited text on “Budget”';

void main() {
  Future<CoreKit> shownRun(
    WidgetTester tester, {
    bool typeChanged = false,
  }) async {
    final kit = CoreKit();
    await kit.show(tester, [TablePart(expenses)]);
    final (table, amount) = (kit.core.tables.single.id, kit.id('amount'));
    addAutomation(
      kit,
      'Flag large expenses',
      conditions: [
        BridgeFilter(
          field: amount,
          matches: .above,
          value: cell(.number, number: 500),
        ),
      ],
      steps: [
        const BridgeStep(kind: .notify, cells: [], message: 'Large'),
        BridgeStep(
          kind: .notify,
          cells: const [],
          message: 'Paid',
          onlyIf: [
            BridgeFilter(
              field: kit.id('name'),
              matches: .is_,
              value: cell(.text, text: 'Rent'),
            ),
          ],
        ),
      ],
    );
    if (typeChanged) {
      kit.change(
        mutation(.setFieldKind, block: table, field: amount, fieldKind: .text),
      );
    }
    kit.change(
      mutation(
        .setCell,
        block: table,
        row: kit.id(expenses.first.id),
        field: amount,
        cell: typeChanged
            ? cell(.text, text: '600')
            : cell(.number, number: 600),
      ),
    );
    await tap(tester, find.byKey(const Key('sidebar history')));
    return kit;
  }

  testWidgets('a stopped run says why', (tester) async {
    await shownRun(tester, typeChanged: true);
    expectText(
      'Stopped. Its steps changed nothing: its condition uses “Amount”, '
      'whose type was changed',
    );
  });

  testWidgets('a run says which of its steps it skipped and why', (
    tester,
  ) async {
    await shownRun(tester);
    expectOne(inHistory(find.textContaining('skipped 1 step')));
    expectOne(
      mentioning(['Step 2', 'notification', 'only if', 'Name', 'Rent']),
    );
  });

  testWidgets('an agent on a linked host is named with its host, also after '
      'the host was unlinked', (tester) async {
    final kit = CoreKit();
    await kit.show(tester, const [TablePart([], fields: assigningFields)]);
    final core = kit.core..link(desk);
    AssigningTable(core, kit.blockAt(0))
      ..automate(assignOf(hostName: 'Build server', role: canEdit))
      ..accept('r1', 'thread-1', over: 'link of $desk');
    core.agent('row add', {'table': 'Expenses'}, over: 'link of $desk');
    await tap(tester, find.byKey(const Key('sidebar history')));
    expectOne(inHistory(find.text('An agent on Build server for you · CLI')));

    core.unlink(desk);
    await tester.pumpAndSettle();
    final by = inHistory(
      find.text('An agent on Build server (no longer linked) for you · CLI'),
    );
    expectOne(by);
    expectOne(
      find.ancestor(
        of: by,
        matching: find.byWidgetPredicate(
          (widget) => widget is Tooltip && widget.message == 'Host ID: $desk',
        ),
      ),
    );
  });

  testWidgets('a change that would have started an Automation says that it '
      'started none', (tester) async {
    final kit = CoreKit();
    await kit.show(tester, [TablePart(expenses)]);
    final table = kit.core.tables.single.id;
    addAutomation(kit, 'Flag expenses');
    kit.core
      ..allowAgent()
      ..agent('row set', {
        'table': table,
        'rows': [kit.id(expenses.first.id)],
        'set': ['Amount=600'],
      });
    await tap(tester, find.byKey(const Key('sidebar history')));
    expectOne(inHistory(find.textContaining('It started none.')));
  });

  testWidgets('an entry lists what it changed, and a refused revert names the '
      'later change', (tester) async {
    final kit = CoreKit();
    await kit.budget(tester, const [TextPart('Rent')]);
    kit.styleTwice();
    kit.write(edit(.insert, at: 5, text: ' due'));
    await tap(tester, find.byKey(const Key('sidebar history')));
    await tap(tester, inHistory(find.text(textEdited)).first);
    expectOne(inHistory(find.text('removed: Rent → added: Rent due')));

    await tap(tester, inHistory(find.text(textEdited)).at(2));
    await tap(tester, find.text('Revert change'));
    expectOne(find.textContaining('the same thing: $textEdited.'));
    await tap(tester, find.text('Show the later change'));
    expect(
      kit.core.called('entry_changes').last['actions'],
      kit.core.entries()[1].actions,
    );

    final notices = <String>[];
    kit.workspace.notify = (level, text, {undo, open, openLabel, until}) =>
        notices.add(text);
    final held = kit.core.holds['revert'] = Completer<void>();
    await tap(tester, inHistory(find.text(textEdited)).at(2));
    await tester.tap(find.text('Revert change'));
    await tapAndPump(tester, find.text('Revert change'));
    await tester.pump(const Duration(seconds: 1));
    await key(tester, .escape);
    await letArrive(tester, held);
    expect(kit.reverted, hasLength(2));
    expectNone(find.text('Show the later change'));
    expect(notices.single, contains('“$textEdited” changed it later'));

    await tap(tester, find.byKey(const Key('sidebar history')));
    await tap(tester, inHistory(find.text(textEdited)).at(2));
    await tap(tester, find.text('Revert change'));
    await tap(tester, find.text('Restore version…'));
    expectNone(find.text('Show the later change'));
    expectOne(find.textContaining('Restore “Budget” from'));
    expect(find.textContaining('Comes back: '), findsWidgets);
    await tap(tester, find.text('Restore version'));
    expect(kit.core.called('restore').last['page'], kit.page);
    expect(kit.texts, ['Rent']);
  });

  testWidgets('what an agent changed in one turn is one line that goes back '
      'at once, says what stays and comes back with Undo', (tester) async {
    final kit = CoreKit();
    await kit.show(tester, [TablePart(expenses)]);
    final table = kit.core.tables.single.id;
    final [first, second, ...] = expenses;
    void sets(String row, String amount) => kit.core.agent('row set', {
      'table': table,
      'rows': [kit.id(row)],
      'set': ['Amount=$amount'],
    }, run: 'run-1');
    Object? amountOf(String row) => kit.core
        .rowsOf(table)
        .firstWhere((kept) => kept.id == kit.id(row))
        .cells
        .firstWhere((cell) => cell.field == kit.id('amount'))
        .value
        .number;
    final before = amountOf(second.id);
    final area = kit.core.areas.first.id;
    kit.core.allowAgent();
    sets(first.id, '700');
    sets(second.id, '800');
    kit.core.agent('page new', {'title': 'Guide'}, run: 'run-1');
    kit.change(
      mutation(
        .setCell,
        block: table,
        row: kit.id(first.id),
        field: kit.id('amount'),
        cell: cell(.number, number: 5),
      ),
    );
    List<String> pages() => [
      for (final page in kit.workspace.pages(area).value) page.title,
    ];
    await tap(tester, find.byKey(const Key('sidebar history')));
    await tap(tester, inHistory(find.textContaining(' and 2 more')).first);
    await tap(tester, inHistory(find.text('Revert 3 changes')));
    expect([amountOf(first.id), amountOf(second.id)], [5, before]);
    expect(pages(), isNot(contains('Guide')));
    final told = inside(keyed('reverted'), find.textContaining('“Amount”'));
    expectOne(told);
    await tap(tester, inside(keyed('reverted'), find.text('Undo')));
    expect([amountOf(first.id), amountOf(second.id)], [5, 800]);
    expect(pages(), contains('Guide'));
    expectNone(told);
  });

  testWidgets('a revert dismissed while it loads still shows in History', (
    tester,
  ) async {
    final kit = CoreKit();
    await kit.budget(tester, const [TextPart('October')]);
    kit.write(edit(.insert, at: 8, text: ' 2026'));
    final held = kit.core.holds['revert'] = Completer<void>();
    await tap(tester, find.byKey(const Key('sidebar history')));
    await tap(tester, inHistory(find.text(textEdited)).first);
    await tapAndPump(tester, find.text('Revert change'));
    await key(tester, .escape);
    held.complete();
    await tester.pumpAndSettle();
    await tap(tester, find.byKey(const Key('sidebar history')));
    expect(inHistory(find.text('Reverted: $textEdited')), findsWidgets);
  });

  testWidgets('⌘Z undoes your last change and ⇧⌘Z redoes it, also while '
      'typing', (tester) async {
    final kit = CoreKit();
    await kit.show(tester, const [TextPart('October')]);
    await tap(tester, section(0));
    await tester.sendKeyDownEvent(.metaLeft);
    await tester.sendKeyEvent(.keyZ);
    await tester.sendKeyDownEvent(.shiftLeft);
    await tester.sendKeyEvent(.keyZ);
    await tester.sendKeyUpEvent(.shiftLeft);
    await tester.sendKeyUpEvent(.metaLeft);
    await tester.pumpAndSettle();
    expect(kit.core.called('undo'), hasLength(1));
    expect(kit.core.called('redo'), hasLength(1));
    expect(kit.texts, ['October']);
  });

  testWidgets('Ctrl+Y redoes the last change on Linux', (tester) async {
    final kit = CoreKit();
    await kit.show(tester, const [TextPart('October')]);
    await tap(tester, section(0));
    await chord(tester, .controlLeft, .keyZ);
    await chord(tester, .controlLeft, .keyY);
    expect(kit.core.called('undo'), hasLength(1));
    expect(kit.core.called('redo'), hasLength(1));
  }, variant: TargetPlatformVariant.only(.linux));

  Future<void> askToPurge(WidgetTester tester, Finder menu) async {
    await tap(tester, menu);
    await tap(tester, find.text('Delete earlier versions…'));
    expectOne(find.textContaining('Delete the earlier versions'));
  }

  testWidgets('a deleted Table\'s entry deletes it for good after asking, and '
      'a Table\'s menu deletes its earlier versions', (tester) async {
    final kit = CoreKit();
    await kit.show(tester, const [TablePart([])]);
    final table = kit.core.tables.single.id;
    final bills = kit
        .change(
          mutation(.createTable, area: kit.core.areas.single.id, text: 'Bills'),
        )
        .block;
    final deletion = kit.change(mutation(.deleteTable, block: bills));
    await tap(tester, find.byKey(const Key('sidebar history')));
    await tap(tester, inHistory(find.text('Deleted the Table “Bills”')).first);
    await tap(tester, find.text('Show in Trash'));
    await tap(tester, find.text('Delete for good…'));
    await key(tester, .enter);
    expectNone(find.text('Delete for good'));
    expect(kit.core.called('purge_trash'), isEmpty);
    await tapTexts(tester, ['Delete for good…', 'Cancel']);
    expect(kit.core.called('purge_trash'), isEmpty);
    await tapTexts(tester, ['Delete for good…', 'Delete for good']);
    expect(kit.core.called('purge_trash').single['action'], deletion.action);
    expectOne(find.text('Trash is empty'));

    await tap(tester, find.byTooltip('Close'));
    kit.workspace.openTable(table);
    await tester.pumpAndSettle();
    await askToPurge(tester, find.byKey(const Key('table actions')));
    expectOne(
      find.textContaining('Existing dates will no longer start Automations.'),
    );
    await tap(tester, find.text('Cancel'));
    expect(kit.purged, isEmpty);
    await askToPurge(tester, find.byKey(const Key('table actions')));
    await tap(tester, find.text('Delete earlier versions'));
    expect(kit.purged.last, (null, table, null));

    final notices = <String>[];
    kit.workspace.notify = (level, text, {undo, open, openLabel, until}) =>
        notices.add(text);
    kit.core.answers['purge'] = 'disk full';
    await askToPurge(tester, find.byKey(const Key('table actions')));
    await tap(tester, find.text('Delete earlier versions'));
    expect(notices, [
      'Liquid deleted the earlier versions, but the database log on this '
          'device still holds the content. Quit and reopen Liquid to clear '
          'the log: disk full',
    ]);
  });

  testWidgets('a Page\'s history deletes its earlier versions after asking', (
    tester,
  ) async {
    final kit = CoreKit();
    await kit.twoVersions(tester);
    await tap(tester, find.byTooltip('Page history'));
    await tester.pump(const Duration(milliseconds: 300));
    await tester.pumpAndSettle();
    final menu = find.byKey(const Key('page history actions'));
    await askToPurge(tester, menu);
    await tap(tester, find.text('Cancel'));
    expect(kit.purged, isEmpty);
    await askToPurge(tester, menu);
    await tap(tester, find.text('Delete earlier versions'));
    expect(kit.purged.single, (kit.page, null, null));
  });

  testWidgets('a host name that holds another host’s address shows its own', (
    tester,
  ) async {
    final kit = CoreKit();
    await kit.show(tester, const [TablePart([])]);
    kit.core
      ..link('real', name: 'Build server')
      ..link('fake', name: 'Mine at REAL');
    await tester.pumpAndSettle();
    expect(
      kit.workspace.hostShown('fake', 'Mine at REAL'),
      '“Mine at REAL” at \u2068fake\u2069',
    );
  });

  for (final hidden in [true, false]) {
    testWidgets(
      'Shared Table restore ${hidden ? 'asks first' : 'counts every Page'}',
      (tester) async {
        final kit = CoreKit();
        await kit.budget(tester, [
          const TextPart('May'),
          TablePart(expenses, hidden: 'expenses'),
        ]);
        final section = kit.blockAt(0);
        final table = kit.id('expenses');
        final area = kit.core.areas.first.id;
        void show(String page) {
          kit.change(
            mutation(.addTableView, page: page, block: table, text: ''),
          );
        }

        for (var i = 0; i < (hidden ? 1 : 51); i++) {
          final page = kit
              .change(mutation(.createPage, area: area, text: 'Overview $i'))
              .page!;
          if (i == 50) {
            final other = kit.change(
              mutation(.addDatabaseBlock, page: page, text: 'Costs'),
            );
            kit.change(
              mutation(
                .setViewTables,
                page: page,
                view: other.view,
                tables: [other.block!, table],
              ),
            );
          } else {
            show(page);
            if (i == 0) show(page);
          }
        }
        if (!hidden) show(kit.page);
        kit.later(const Duration(minutes: 10));
        kit.change(
          mutation(
            .editSection,
            page: kit.page,
            block: section,
            edits: [edit(.insert, at: 1, text: 'In ')],
          ),
        );
        kit.later(const Duration(minutes: 10));
        if (hidden) show(kit.page);
        kit.change(
          mutation(
            .setCell,
            block: table,
            row: kit.id(expenses.first.id),
            field: kit.id('amount'),
            cell: cell(.number, number: 99),
          ),
        );
        await tap(tester, find.byTooltip('Page history'));
        await tester.pump(const Duration(milliseconds: 300));
        await tester.pumpAndSettle();
        await tap(tester, inHistory(find.text(textEdited)).first);
        Future<void> ask() => tap(tester, find.text('Restore version…'));
        await ask();
        double amount() => kit.core
            .rowsOf(table)
            .first
            .cells
            .singleWhere((c) => c.field == kit.id('amount'))
            .value
            .number;
        expect(amount(), 99);
        expectOne(
          inside(
            find.byType(RestoreDialog),
            find.textContaining(RegExp('Expenses.*\\b${hidden ? 1 : 51}\\b')),
          ),
        );
        if (hidden) {
          await key(tester, .escape);
          expect(amount(), 99);
          await ask();
        }
        await tap(tester, find.text('Restore version'));
        expect(amount(), 84.2);
      },
    );
  }

  testWidgets('Restore tells that a View waits for its Table', (tester) async {
    final kit = CoreKit();
    await kit.show(tester, [const TextPart('May'), TablePart(expenses)]);
    final table = kit.core.tables.single.id;
    final told = <String>[];
    kit.workspace.notify = (_, text, {undo, open, openLabel, until}) =>
        told.add(text);
    kit.later(const Duration(minutes: 10));
    final view = kit.core
        .viewsOf(kit.page)
        .firstWhere((view) => view.kind == .database);
    final removed = await kit.workspace.apply(
      mutation(.removeView, page: kit.page, view: view.id),
    );
    await kit.workspace.apply(mutation(.deleteTable, block: table));
    await kit.workspace.revertChanges([removed.action]);
    told.clear();
    await tap(tester, find.byTooltip('Page history'));
    await tester.pump(const Duration(milliseconds: 300));
    await tester.pumpAndSettle();
    await tap(tester, inHistory(find.textContaining('Created the Table')));
    await tap(tester, find.text('Restore version…'));
    await tester.pump(const Duration(milliseconds: 300));
    await tester.pumpAndSettle();
    await tap(tester, find.text('Restore version'));
    await tester.pump(const Duration(milliseconds: 300));
    await tester.pumpAndSettle();
    expect(told, [
      allOf(
        contains('View'),
        contains('comes back'),
        contains('Table'),
        contains('restored'),
      ),
    ]);
  });
}
