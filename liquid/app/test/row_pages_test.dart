import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/workspace/history_line.dart';

import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/rust/api/section.dart' show BridgeMark;
import 'package:liquid/src/rust/third_party/liquid_core.dart';
import 'package:liquid/src/workspace/cell_values.dart';
import 'package:liquid/src/workspace/explorer.dart';
import 'package:liquid/src/workspace/row_fields.dart';
import 'package:liquid/src/workspace/table_data.dart' show cellOf;
import 'package:liquid/src/workspace/table_tabs.dart' show copiedTab;

import 'package:liquid/src/workspace/section/section_model.dart' show edit;

import 'core_kit.dart';
import 'focus_kit.dart';
import 'row_pages_kit.dart';

void main() {
  _opening();
  _onThePage();
  _cards();
  _elsewhere();
}

final _header = find.byKey(const Key('page-header'));

void _opening() {
  testWidgets('Linked from lands at the linked words on a row Page', (
    tester,
  ) async {
    final kit = TicketKit();
    await kit.showTickets(tester);
    final page = kit.pageOf('t2');
    final to = kit.pageOf('e1');
    const before = 'First line.\nSee ';
    final added = kit.change(
      mutation(.addSection, page: page, text: '${before}exports.'),
    );
    kit.change(
      mutation(
        .editSection,
        page: page,
        block: added.block,
        edits: [
          edit(
            .mark,
            at: before.length + 1,
            end: before.length + 8,
            marks: [BridgeMark(kind: .link, url: 'liquid://page/$to')],
          ),
        ],
      ),
    );
    await kit.openRow(tester, kit.epics, 'e1');
    await tap(tester, find.text('Linked from'));
    await tap(tester, find.text('See exports.', findRichText: true));
    expect(kit.titleShown(tester), 'Quotes are lost');
    expect(editorOf(tester, 0).selection.extent, (para: 1, offset: 4));
  });

  testWidgets('Linked from opens only the tickets of this epic', (
    tester,
  ) async {
    final kit = TicketKit();
    await kit.showTickets(tester);
    await kit.openRow(tester, kit.epics, 'e1');
    await tap(tester, find.text('Linked from'));
    await tap(tester, find.text('CSV export breaks', findRichText: true));
    expectOne(kit.gridCell('t1', 'title'));
    expectNone(kit.gridCell('t2', 'title'));
    expectOne(find.text('Epic is Reliable exports'));
    await tap(tester, find.byKey(const Key('table filter')));
    await tap(tester, find.byTooltip('Remove'));
    expectOne(kit.gridCell('t2', 'title'));
  });

  testWidgets('Open on a row’s first cell shows its fields and writes nothing; '
      'the first character makes its Page', (tester) async {
    final kit = TicketKit();
    await kit.showTickets(tester);
    final mouse = await tester.createGesture(kind: .mouse);
    await mouse.addPointer(location: const Offset(1300, 850));
    addTearDown(mouse.removePointer);
    expectNone(find.byKey(const Key('open row')));
    await mouse.moveTo(tester.getCenter(kit.gridCell('t2', 'title')));
    await tester.pumpAndSettle();
    final written = kit.core.applied.length;
    await tap(tester, find.byKey(const Key('open row')));

    expect(kit.titleShown(tester), 'Quotes are lost');
    expectOne(inside(_header, find.text('Tickets')));
    expectOne(find.text('Status'));
    expectOne(sectionText('Type to write, or / for Blocks.'));
    expect(kit.core.applied.length, written);
    expect(kit.placeOf('t2').written, isFalse);

    await place(tester, 0, (para: 0, offset: 0));
    await typeIn(tester, 'A');
    expect(kit.placeOf('t2').written, isTrue);

    await tap(tester, find.byKey(const Key('row page table')));
    expect(kit.workspace.open.value?.table, kit.tickets);
    expectOne(inside(kit.gridCell('t2', 'title'), rowPageMark));
    expectNone(inside(kit.gridCell('t1', 'title'), rowPageMark));
  });

  testWidgets('Alt with an arrow goes back and forward on Linux, but not '
      'while a Table or the caret in text takes it', (tester) async {
    final kit = TicketKit();
    await kit.showTickets(tester);
    String? shown() => kit.workspace.open.value?.rowOf;
    Future<void> leaveText() async {
      FocusManager.instance.primaryFocus?.unfocus();
      await tester.pumpAndSettle();
    }

    await tap(tester, kit.gridCell('t2', 'title'));
    await key(tester, .space);
    expect(shown(), kit.tickets);
    await leaveText();
    await chord(tester, .altLeft, .arrowLeft);
    expect(shown(), isNull);

    await chord(tester, .altLeft, .arrowRight);
    expect(shown(), isNull);
    await leaveText();
    await chord(tester, .altLeft, .arrowRight);
    expect(shown(), kit.tickets);

    await place(tester, 0, (para: 0, offset: 0));
    await chord(tester, .altLeft, .arrowLeft);
    expect(shown(), kit.tickets);
  }, variant: TargetPlatformVariant.only(.linux));

  testWidgets('a row that is found late does not open over what came next', (
    tester,
  ) async {
    final kit = TicketKit();
    await kit.showTickets(tester);
    final here = kit.workspace.open.value;
    final late = kit.workspace.openRow(kit.tickets, kit.id('t1'));
    kit.workspace.dropPendingPlacements();
    await late;
    await tester.pumpAndSettle();
    expect(kit.workspace.open.value, here);

    final found = kit.workspace.openPageById(kit.pageOf('t2'));
    kit.workspace.openTable(kit.epics);
    expect(await found, isTrue);
    await tester.pumpAndSettle();
    expect(kit.workspace.open.value?.table, kit.epics);
  });
}

void _onThePage() {
  String? storedGoal(TicketKit kit) => kit.core
      .rowsOf(kit.epics)
      .single
      .cells
      .firstWhere((cell) => cell.field == kit.id('goal'))
      .value
      .text;
  final goal = inside(find.byType(RowFields), find.byType(TextField));

  testWidgets(
    'a reloaded row field shows the new text and keeps a conflicting draft',
    (tester) async {
      final kit = TicketKit();
      await kit.showTickets(tester);
      void set(String text) => kit.change(
        mutation(
          .setCell,
          block: kit.epics,
          row: kit.id('e1'),
          field: kit.id('goal'),
          cell: cell(.text, text: text),
        ),
      );
      set('old');
      await kit.openRow(tester, kit.epics, 'e1');
      set('new');
      await tester.pumpAndSettle();
      String shown() => tester.widget<TextField>(goal).controller!.text;
      expect(shown(), 'new');
      await tester.enterText(goal, 'mine');
      set('theirs');
      await tester.pumpAndSettle();
      await key(tester, .tab);
      expect(storedGoal(kit), 'theirs');
      expect(shown(), 'mine');
      expect(
        kit.workspace.pendingValues.refusal(
          kit.epics,
          kit.id('e1'),
          kit.id('goal'),
        ),
        isNotNull,
      );
      await tap(tester, goal);
      await key(tester, .escape);
      expect(shown(), 'theirs');
    },
  );

  testWidgets('a row field checks its base even after the save is queued', (
    tester,
  ) async {
    final kit = TicketKit();
    await kit.showTickets(tester);
    await kit.openRow(tester, kit.epics, 'e1');
    await tester.enterText(goal, 'draft');
    final gate = kit.core.gate = Completer();
    await key(tester, .tab);
    kit.change(
      mutation(
        .setCell,
        block: kit.epics,
        row: kit.id('e1'),
        field: kit.id('goal'),
        cell: cell(.text, text: 'elsewhere'),
      ),
    );
    await letArrive(tester, gate);
    expect(storedGoal(kit), 'elsewhere');
    expect(tester.widget<TextField>(goal).controller!.text, 'draft');
  });

  for (final how in ['Discard change', 'Escape']) {
    testWidgets('a conflicting row title can be renamed after $how', (
      tester,
    ) async {
      final kit = TicketKit();
      await kit.showTickets(tester);
      await kit.openRow(tester, kit.epics, 'e1');
      await tester.enterText(keyed('page-title'), 'My title');
      kit.change(
        mutation(
          .setCell,
          block: kit.epics,
          row: kit.id('e1'),
          field: kit.core.database(kit.epics).fields.first.id,
          cell: cell(.text, text: 'Their title'),
        ),
      );
      await tester.pumpAndSettle();
      await key(tester, .tab);
      String? stored() =>
          kit.core.rowsOf(kit.epics).single.cells.single.value.text;
      expect((stored(), kit.titleShown(tester)), ('Their title', 'My title'));
      if (how == 'Escape') {
        await tap(tester, keyed('page-title'));
        await key(tester, .escape);
      } else {
        await tap(tester, inside(keyed('unsaved value'), find.text(how)));
      }
      expect(
        (stored(), kit.titleShown(tester)),
        ('Their title', 'Their title'),
      );
      await tester.enterText(keyed('page-title'), 'Next');
      await key(tester, .tab);
      expect(stored(), 'Next');
      final left = kit.workspace.mayClose(() {});
      await tester.pumpAndSettle();
      expect(await left, isTrue);
    });
  }

  testWidgets('the title is the row’s first field and is written once, on '
      'leaving it', (tester) async {
    final kit = TicketKit();
    await kit.showTickets(tester);
    await kit.openRow(tester, kit.tickets, 't1');
    final title = find.byKey(const Key('page-title'));
    await tester.enterText(title, 'CSV');
    await tester.enterText(title, 'CSV export fails');
    await tester.pumpAndSettle();
    expect(kit.applied(.setCell), isEmpty);
    await key(tester, .enter);
    final set = kit.applied(.setCell).single;
    expect(
      (set.block, set.row, set.field, set.cell?.text),
      (kit.tickets, kit.id('t1'), kit.id('title'), 'CSV export fails'),
    );
    expectOne(inside(_header, find.text('CSV export fails')));
    kit.change(mutation(.removeRow, block: kit.tickets, row: kit.id('t1')));
    await tester.pumpAndSettle();
    expect(kit.workspace.open.value, isNull);
  });

  testWidgets('an invalid number explains the error until Escape', (
    tester,
  ) async {
    final kit = TicketKit();
    await kit.showTickets(tester);
    kit.change(
      mutation(
        .addField,
        block: kit.epics,
        last: true,
        text: 'Cost',
        fieldKind: .number,
      ),
    );
    final cost = kit.core.database(kit.epics).fields.last.id;
    kit.change(
      mutation(
        .setFieldFormat,
        block: kit.epics,
        field: cost,
        format: const BridgeNumberFormat(
          style: .plain,
          currency: '',
          decimals: 1,
          thousands: false,
        ),
      ),
    );
    kit.change(
      mutation(
        .setCell,
        block: kit.epics,
        row: kit.id('e1'),
        field: cost,
        cell: numberValue(2026.125),
      ),
    );
    await kit.openRow(tester, kit.epics, 'e1');
    final field = inside(find.byType(RowFields), find.byType(TextField)).last;
    String shown() => tester.widget<TextField>(field).controller!.text;
    expect(shown(), '2026.1');
    await tap(tester, field);
    expect(shown(), '2026.125');
    await tester.enterText(field, 'abc');
    await key(tester, .tab);
    final warning = find.byWidgetPredicate(
      (w) => w is Text && (w.data?.contains('abc') ?? false),
    );
    expectOne(warning);
    await tap(tester, field);
    await key(tester, .escape);
    expect(shown(), '2026.125');
    await key(tester, .tab);
    expect(shown(), '2026.1');
    expectNone(warning);
  });

  testWidgets('quit saves the focused row field before disposal', (
    tester,
  ) async {
    final kit = TicketKit();
    await kit.showTickets(tester);
    await kit.openRow(tester, kit.epics, 'e1');
    await tester.enterText(goal, 'Keep me');
    await kit.workspace.drain();
    expect(kit.applied(.setCell).single.cell!.text, 'Keep me');
  });

  testWidgets('quit keeps a valid date in the open row picker', (tester) async {
    final kit = TicketKit();
    await kit.showTickets(tester);
    await kit.openRow(tester, kit.tickets, 't1');
    await tap(tester, find.byKey(Key('pick ${kit.id('due')}')));
    await tester.enterText(
      inside(keyed('date picker'), find.byType(TextField)),
      '2027-02-13',
    );
    await kit.workspace.drain();
    expect(kit.applied(.setCell).single.cell!.text, '2027-02-13');
  });

  testWidgets('a rejected row date stays in the picker until Escape', (
    tester,
  ) async {
    final kit = TicketKit();
    await kit.showTickets(tester);
    await kit.openRow(tester, kit.tickets, 't1');
    final due = kit.id('due');
    final picker = find.byKey(Key('pick $due'));
    final date = inside(keyed('date picker'), find.byType(TextField));
    await tap(tester, picker);
    await tester.enterText(date, '2027-02-13');
    kit.change(
      mutation(
        .setCell,
        block: kit.tickets,
        row: kit.id('t1'),
        field: due,
        cell: cell(.date, text: '2027-05-15'),
      ),
    );
    await tester.pumpAndSettle();
    await key(tester, .enter);
    await tap(tester, picker);
    expect(tester.widget<TextField>(date).controller!.text, '2027-02-13');
    await key(tester, .escape);
    await tap(tester, picker);
    expect(tester.widget<TextField>(date).controller!.text, contains('15'));
  });

  testWidgets('an unwritten Page starts from a template', (tester) async {
    final kit = TicketKit();
    await kit.showTickets(tester);
    await kit.workspace.templates.save(kit.page);
    await tester.pumpAndSettle();
    final template = kit.workspace.templates.own.single;
    await kit.openRow(tester, kit.tickets, 't1');
    await tap(tester, find.byKey(ValueKey('start from ${template.id}')));
    expect(kit.core.viewsOf(kit.pageOf('t1')).map((view) => view.title), [
      'Tickets',
      'Epics',
    ]);
  });

  testWidgets('Delete row leads back to the Table and says that its Page went '
      'with it', (tester) async {
    final kit = TicketKit();
    await kit.showTickets(tester, written: {'t1': 'Steps to see it'});
    await kit.openRow(tester, kit.tickets, 't1');
    final page = kit.pageOf('t1');
    await tap(tester, find.byKey(const Key('page menu')));
    expectNone(find.byKey(const Key('duplicate page')));
    expectNone(find.byKey(const Key('protect page')));
    expectNone(find.byKey(const Key('delete page')));
    await tap(tester, find.byKey(const Key('delete row')));
    expect(kit.workspace.open.value?.table, kit.tickets);
    expect(kit.core.rowsOf(kit.tickets).single.id, kit.id('t2'));
    expect(kit.workspace.rowPages.gone(page), isTrue);
    expectOne(find.textContaining('Deleted “CSV export breaks” with its Page'));
    final later = kit.change(mutation(.addRow, block: kit.epics)).row;
    await tap(tester, find.byKey(const Key('status undo')));
    expect(kit.core.rowsOf(kit.epics).map((row) => row.id), contains(later));
    expect(kit.core.rowsOf(kit.tickets), hasLength(2));
    expect(kit.core.textsOf(kit.pageOf('t1')), ['Steps to see it']);

    final (unread, row) = (kit.pageOf('t2'), kit.id('t2'));
    kit.change(mutation(.removeRow, block: kit.tickets, row: row));
    await kit.workspace.rowPages.read(kit.tickets, row, page: unread);
    expect(kit.workspace.rowPages.gone(unread), isTrue);
  });

  testWidgets('a row whose Page is read elsewhere names the readers before it '
      'is deleted', (tester) async {
    final kit = TicketKit();
    await kit.showTickets(tester, written: {'t1': 'Steps to see it'});
    final page = kit.pageOf('t1');
    final chart = kit.change(mutation(.addChartBlock, page: page)).block;
    final costs = kit.change(mutation(.addCalculationBlock, page: kit.page));
    kit
      ..renameView(costs, 'Costs')
      ..change(
        mutation(
          .setLine,
          page: kit.page,
          block: costs.block,
          line: kit.linesOf(costs.block!).first.id,
          lineSetup: LineSetup(
            label: 'Sum',
            formula: 'SUM({$page.$chart})',
            style: .plain,
          ),
        ),
      );
    await tester.pumpAndSettle();
    await kit.openRow(tester, kit.tickets, 't1');
    await tap(tester, find.byKey(const Key('page menu')));
    await tap(tester, find.byKey(const Key('delete row')));
    expectOne(find.textContaining('Costs'));
    expectOne(find.text('Delete the row “CSV export breaks”?'));
    expect(kit.core.rowsOf(kit.tickets), hasLength(2));
    await tap(tester, find.text('Delete row').last);
    expect(kit.core.rowsOf(kit.tickets).single.id, kit.id('t2'));
  });

  testWidgets('Restore asks for text or fields only when both differ', (
    tester,
  ) async {
    final kit = TicketKit();
    await kit.showTickets(tester, written: {'t1': 'Steps to see it'});
    final page = kit.pageOf('t1');
    kit.core.pass(const Duration(minutes: 10));
    final block = kit.core.viewsOf(page).single.block;
    kit.change(
      mutation(
        .editSection,
        page: page,
        block: block,
        edits: [edit(.insert, at: 1, text: 'All ')],
      ),
    );
    void close() => kit.core
      ..allowAgent()
      ..agent('row set', {
        'table': kit.tickets,
        'rows': [kit.id('t1')],
        'set': ['Status=Done'],
      });
    close();
    String status() => kit.core
        .rowsOf(kit.tickets)
        .first
        .cells
        .firstWhere((cell) => cell.field == kit.id('status'))
        .value
        .text!;
    await kit.openRow(tester, kit.tickets, 't1');
    Future<void> loaded() async {
      await tester.pump(const Duration(milliseconds: 300));
      await tester.pumpAndSettle();
    }

    await tap(tester, find.byTooltip('Page history'));
    await loaded();
    final history = find.byKey(const Key('history'));
    expectOne(inside(history, find.text('Status')));

    await tap(tester, find.byType(HistoryRow).at(1));
    await loaded();
    await tap(tester, inside(history, find.text('Restore version…')));
    await tap(tester, find.text('Restore version'));
    expect(status(), kit.id('open'));
    expect(kit.core.textsOf(page), ['All Steps to see it']);

    close();
    await loaded();
    await tap(tester, find.byType(HistoryRow).last);
    await loaded();
    await tap(tester, inside(history, find.text('Restore version…')));
    await tap(tester, find.text('Restore text'));
    expect(kit.core.textsOf(page), ['Steps to see it']);
    expect(status(), kit.id('done'));
  });
}

void _cards() {
  final popover = find.byKey(const Key('row popover'));

  testWidgets('Tab reaches a card, ⏎ opens it, Esc returns to it and ⌘⏎ opens '
      'the Page', (tester) async {
    final semantics = tester.ensureSemantics();
    final kit = TicketKit();
    await kit.showTickets(
      tester,
      layout: .board,
      written: {'t2': 'Seen on import'},
    );
    expectOne(find.bySemanticsLabel(RegExp('^Quotes are lost, has a Page')));
    final card = find.byKey(const Key('board card')).at(1);
    await tabTo(tester, card);
    await key(tester, .enter);
    expectOne(popover);
    await key(tester, .escape);
    expectNone(popover);
    await chord(tester, .metaLeft, .enter);
    expect(kit.titleShown(tester), 'Quotes are lost');
    semantics.dispose();
  });
}

void _elsewhere() {
  testWidgets('a linked row shows its mark and a click opens its Page', (
    tester,
  ) async {
    final kit = TicketKit();
    await kit.showTickets(tester, written: {'e1': 'Every export opens'});
    final link = find.byKey(ValueKey('linked ${kit.id('e1')}'));
    expectOne(inside(link, rowPageMark));
    await tap(tester, link);
    expect(kit.titleShown(tester), 'Reliable exports');
    expectOne(inside(_header, find.text('Epics')));
  });

  testWidgets('deleting a Table says how many of its rows have a Page', (
    tester,
  ) async {
    final kit = TicketKit();
    await kit.showTickets(tester, written: {'t1': 'Steps to see it'});
    await kit.workspace.rename(kit.page, 'Support');
    await kit.workspace.apply(
      mutation(.addDatabaseBlock, page: kit.pageOf('t1'), text: 'Checklist'),
    );
    await tester.pumpAndSettle();
    final tree = find.byType(Explorer);
    await tap(tester, inside(tree, find.byKey(const Key('disclosure'))));
    expectNone(inside(tree, find.text('Checklist')));
    final filter = inside(tree, find.text('Tables'));
    await tap(tester, filter);
    expectOne(inside(tree, find.text('Checklist')));
    expectOne(inside(tree, find.text('Support › Tickets › CSV export breaks')));
    kit.change(
      mutation(
        .setCell,
        block: kit.tickets,
        row: kit.id('t1'),
        field: kit.core.database(kit.tickets).fields.first.id,
        cell: cell(.text, text: 'Updated'),
      ),
    );
    await tester.pumpAndSettle();
    expectOne(inside(tree, find.text('Support › Tickets › Updated')));
    await tap(tester, filter);
    kit.workspace.openTable(kit.tickets);
    await tester.pumpAndSettle();
    await tap(tester, find.byKey(const Key('table actions')));
    await tap(tester, find.text('Move to Trash'));
    expectTextWith('Checklist goes with it');
    expectTextWith('Its 2 rows go with it, 1 of them with a Page');
  });

  testWidgets('a new row on a row’s Page is linked to that row', (
    tester,
  ) async {
    final kit = TicketKit();
    await kit.showTickets(tester);
    await kit.openRow(tester, kit.epics, 'e1');
    final page = kit.pageOf('e1');
    await kit.workspace.apply(
      mutation(.addTableView, page: page, block: kit.tickets, text: 'Own'),
    );
    final view = kit.core.viewsOf(page).single;
    final tab = view.tabs.first;
    final own = BridgeFilter(field: kit.id('epic'), matches: .thisRow);
    await kit.workspace.apply(
      mutation(
        .setTab,
        page: page,
        view: view.id,
        tab: tab.id,
        tabs: [
          tab,
          copiedTab(tab, filters: [own]),
        ],
      ),
    );
    await tester.pumpAndSettle();
    await tap(tester, find.text('New').last);
    final row = kit.core.rowsOf(kit.tickets).last;
    expect(cellOf(row, kit.id('epic'))!.links.single.id, kit.id('e1'));
    await kit.workspace.undo();
    expect(
      kit.core.rowsOf(kit.tickets).map((r) => r.id),
      isNot(contains(row.id)),
    );
  });

  testWidgets('a row’s Page not yet known opens by its id', (tester) async {
    final kit = TicketKit();
    await kit.showTickets(tester, written: {'t1': 'Semicolon separated'});
    kit.workspace.openPageById(kit.pageOf('t1')).ignore();
    await tester.pumpAndSettle();
    expect(kit.workspace.open.value?.row, kit.id('t1'));
  });
}
