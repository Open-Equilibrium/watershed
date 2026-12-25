import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/calculation.dart';
import 'package:liquid/src/rust/api/chart.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/rust/api/templates.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/workspace/explorer.dart';
import 'package:liquid/src/workspace/row_fields.dart';
import 'package:liquid/src/workspace/section/section_model.dart' show edit;
import 'package:liquid/src/workspace/workspace_state.dart';
import 'package:liquid/src/workspace/workspace_templates.dart';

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

  testWidgets('Space opens the selected row, ⌘⏎ opens it in a new tab, and '
      'going back selects the same row', (tester) async {
    final kit = TicketKit();
    await kit.showTickets(tester);
    await tap(tester, kit.gridCell('t2', 'title'));
    await key(tester, .space);
    expect(kit.titleShown(tester), 'Quotes are lost');

    await chord(tester, .metaLeft, .bracketLeft);
    expect(kit.workspace.open.value?.page, kit.page);
    await chord(tester, .metaLeft, .enter);
    expect(kit.workspace.open.value?.row, kit.id('t2'));
    await chord(tester, .metaLeft, .keyW);
    expect(kit.workspace.open.value?.page, kit.page);
  });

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

  testWidgets('Space ticks a checkbox instead of opening the row', (
    tester,
  ) async {
    final kit = CoreKit();
    await kit.show(tester, [TablePart(expenses)]);
    await tap(
      tester,
      find.byKey(ValueKey('cell ${kit.id('r2')} ${kit.id('paid')}')),
    );
    await key(tester, .space);
    expect(kit.workspace.open.value?.rowOf, isNull);
  });

  testWidgets('the row menu opens the row here or in a new tab', (
    tester,
  ) async {
    final kit = TicketKit();
    await kit.showTickets(tester);
    final mouse = await tester.createGesture(kind: .mouse);
    await mouse.addPointer(location: const Offset(1300, 850));
    addTearDown(mouse.removePointer);
    await mouse.moveTo(tester.getCenter(kit.gridCell('t1', 'title')));
    await tester.pumpAndSettle();
    await tap(tester, find.byKey(const Key('row menu button')));
    final menu = find.byKey(const Key('row menu'));
    expectOne(inside(menu, find.text('Open in new tab')));
    await tap(tester, inside(menu, find.text('Open')));
    expect(kit.titleShown(tester), 'CSV export breaks');
  });
}

void _onThePage() {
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
  });

  testWidgets('↓ goes through the fields and from the last one into the text', (
    tester,
  ) async {
    final kit = TicketKit();
    await kit.showTickets(tester);
    await kit.openRow(tester, kit.epics, 'e1');
    await tabTo(tester, find.byType(RowFields));
    await key(tester, .arrowDown);
    await typeIn(tester, 'Every export opens');
    expect(kit.core.textsOf(kit.pageOf('e1')), ['Every export opens']);
  });

  testWidgets('an unwritten Page starts from a template', (tester) async {
    final kit = TicketKit();
    await kit.showTickets(tester);
    await kit.workspace.templates.save(kit.page, nothingCopied);
    await tester.pumpAndSettle();
    final template = kit.workspace.templates.own.single;
    await kit.openRow(tester, kit.tickets, 't1');
    await tap(tester, find.byKey(ValueKey('start from ${template.id}')));
    expect(kit.core.viewsOf(kit.pageOf('t1')).map((view) => view.title), [
      for (final view in kit.views) view.title,
    ]);
  });

  testWidgets('a row Page of a template stands under Templates', (
    tester,
  ) async {
    final kit = TicketKit();
    await kit.showTickets(tester);
    await kit.workspace.templates.save(
      kit.page,
      BridgeCopied(
        pages: false,
        parts: [BridgeCopiedPart(id: kit.tickets, app: false, rows: true)],
      ),
    );
    await tester.pumpAndSettle();
    final template = kit.workspace.templates.own.single.id;
    final own = kit.core.viewsOf(template).first.block;
    expect(own, isNot(kit.tickets));
    await kit.workspace.openRow(own, kit.core.rowsOf(own).first.id);
    await tester.pumpAndSettle();
    expectOne(inside(_header, find.text('Templates')));
    expect(
      kit.workspace.templates.holdingPage(kit.workspace.open.value!.page),
      template,
    );
    await kit.openRow(tester, kit.epics, 'e1');
    expectNone(inside(_header, find.text('Templates')));
  });

  testWidgets('Delete row leads back to the Table and says that its Page went '
      'with it', (tester) async {
    final kit = TicketKit();
    await kit.showTickets(tester, written: {'t1': 'Steps to see it'});
    await kit.openRow(tester, kit.tickets, 't1');
    await tap(tester, find.byKey(const Key('page menu')));
    expectNone(find.byKey(const Key('duplicate page')));
    expectNone(find.byKey(const Key('protect page')));
    expectNone(find.byKey(const Key('delete page')));
    await tap(tester, find.byKey(const Key('delete row')));
    expect(kit.workspace.open.value?.table, kit.tickets);
    expect(kit.applied(.removeRow).single.row, kit.id('t1'));
    expectOne(find.textContaining('Deleted “CSV export breaks” with its Page'));
    await tap(tester, find.byKey(const Key('status undo')));
    expect(kit.core.rowsOf(kit.tickets), hasLength(2));
    expect(kit.core.textsOf(kit.pageOf('t1')), ['Steps to see it']);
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
          lineSetup: BridgeLineSetup(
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
    expect(kit.applied(.removeRow), isEmpty);
    await tap(tester, find.text('Delete row').last);
    expect(kit.applied(.removeRow).single.row, kit.id('t1'));
  });

  testWidgets('a row deleted elsewhere closes its Page, which then says so', (
    tester,
  ) async {
    final kit = TicketKit();
    await kit.showTickets(tester);
    final page = kit.pageOf('t1');
    await kit.openRow(tester, kit.tickets, 't1');
    kit.change(mutation(.removeRow, block: kit.tickets, row: kit.id('t1')));
    await tester.pumpAndSettle();
    expect(kit.workspace.open.value, isNull);

    kit.workspace.open.value = .rowPage(
      kit.core.areas.first.id,
      page,
      table: kit.tickets,
      row: kit.id('t1'),
    );
    await tester.pumpAndSettle();
    expectOne(find.text('This row was deleted.'));
  });

  testWidgets('a Page opened from a search follows the name and the end of its '
      'row', (tester) async {
    final kit = TicketKit();
    await kit.showTickets(tester);
    final page = kit.pageOf('t1');
    kit.workspace.openRowPage(
      BridgeRowPage(
        page: page,
        area: kit.core.areas.first.id,
        table: kit.tickets,
        row: kit.id('t1'),
        title: 'CSV export breaks',
        written: false,
      ),
    );
    await tester.pumpAndSettle();
    kit.change(
      mutation(
        .setCell,
        block: kit.tickets,
        row: kit.id('t1'),
        field: kit.id('title'),
        cell: cell(.text, text: 'CSV export fails'),
      ),
    );
    await tester.pumpAndSettle();
    expect(kit.workspace.rowPages[page]?.title, 'CSV export fails');
    kit.change(mutation(.removeRow, block: kit.tickets, row: kit.id('t1')));
    await tester.pumpAndSettle();
    expect(kit.workspace.rowPages.gone(page), isTrue);
    expect(kit.workspace.open.value, isNull);
  });

  testWidgets('a recent row that is gone is not asked for again', (
    tester,
  ) async {
    final kit = TicketKit();
    await kit.showTickets(tester);
    final (page, row) = (kit.pageOf('t2'), kit.id('t2'));
    kit.change(mutation(.removeRow, block: kit.tickets, row: row));
    final gone = await kit.workspace.rowPages.read(
      kit.tickets,
      row,
      page: page,
    );
    expect(gone, isNull);
    expect(kit.workspace.rowPages.gone(page), isTrue);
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
    final history = find.byKey(const Key('page history'));
    expectOne(inside(history, find.text('Status')));

    await tap(tester, inside(history, find.text('You')));
    await loaded();
    await tap(tester, inside(history, find.text('Restore version')));
    expect(status(), kit.id('open'));
    expect(kit.core.textsOf(page), ['All Steps to see it']);

    close();
    await loaded();
    await tap(tester, inside(history, find.text('Save point')));
    await loaded();
    await tap(tester, inside(history, find.text('Restore version')));
    await tap(tester, find.text('Restore text'));
    expect(kit.core.textsOf(page), ['Steps to see it']);
    expect(status(), kit.id('done'));
  });
}

void _cards() {
  final popover = find.byKey(const Key('row popover'));

  testWidgets('a card opens its row as a Page, and its line begins the text', (
    tester,
  ) async {
    final kit = TicketKit();
    await kit.showTickets(
      tester,
      layout: .board,
      written: {'t1': 'Steps to see it'},
    );
    final card = find.byKey(const Key('board card'));
    expectOne(rowPageMark);
    await tap(tester, card.first);
    expectOne(inside(popover, find.text('Steps to see it')));
    await tap(tester, inside(popover, find.byKey(const Key('open as page'))));
    expect(kit.titleShown(tester), 'CSV export breaks');

    kit.workspace.open.value = OpenPage(kit.core.areas.first.id, kit.page);
    await tester.pumpAndSettle();
    await tap(tester, card.at(1));
    await tap(tester, inside(popover, find.text('Type to write.')));
    expect(kit.titleShown(tester), 'Quotes are lost');
    await typeIn(tester, 'Seen on import');
    expect(kit.core.textsOf(kit.pageOf('t2')), ['Seen on import']);
  });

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

  testWidgets('a day’s entry shows the mark of its row’s Page', (tester) async {
    final kit = TicketKit();
    await kit.showTickets(
      tester,
      layout: .calendar,
      written: {'t1': 'Steps to see it'},
    );
    final view = kit.views.first;
    await kit.workspace.apply(
      mutation(
        .setTabDate,
        page: kit.page,
        view: view.id,
        tab: view.tabs.first.id,
        field: kit.id('due'),
      ),
    );
    await tester.pumpAndSettle();
    expectOne(find.text('Quotes are lost'));
    expectOne(rowPageMark);
  });
}

void _elsewhere() {
  Finder menuText(String text) =>
      inside(find.byKey(const Key('table query menu')), find.text(text));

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

  testWidgets('a Table on a row’s Page keeps to the rows linked to it, and a '
      'new row gets the link', (tester) async {
    final kit = TicketKit();
    await kit.showTickets(tester);
    await kit.openRow(tester, kit.epics, 'e1');
    final page = kit.pageOf('e1');
    await kit.workspace.apply(
      mutation(
        .addTableView,
        page: page,
        block: kit.tickets,
        text: 'Tickets of this epic',
      ),
    );
    await tester.pumpAndSettle();
    expectOne(find.text('Quotes are lost'));
    await tap(tester, find.byKey(const Key('table filter')));
    await tap(tester, menuText('Add a filter'));
    await tap(tester, find.byKey(const Key('filter field')));
    await tap(tester, menuText('Epic'));
    expect(
      kit.core.viewsOf(page).single.tabs.first.filters.single.matches,
      BridgeMatch.thisRow,
    );
    await key(tester, .escape);
    expectOne(find.text('Epic is this row'));
    expectNone(find.text('Quotes are lost'));
    expectOne(find.text('CSV export breaks'));

    await tap(tester, find.text('New').last);
    final added = kit.applied(.addRow).single;
    final link = added.cells.single;
    expect(
      (added.block, link.field, link.value.links.single.id),
      (kit.tickets, kit.id('epic'), kit.id('e1')),
    );

    kit.change(
      mutation(
        .setViewTables,
        page: page,
        view: kit.core.viewsOf(page).single.id,
        tables: [kit.tickets, kit.epics],
      ),
    );
    await tester.pumpAndSettle();
    await tap(tester, find.text('New').last);
    await tap(tester, find.byKey(Key('new in ${kit.tickets}')));
    await tester.enterText(
      find.byKey(const Key('new row title')),
      'Export to PDF',
    );
    await key(tester, .enter);
    final joined = kit.applied(.addViewRow).single;
    expect(
      [
        for (final cell in joined.cells)
          if (cell.field == kit.id('epic')) cell.value.links.single.id,
      ],
      [kit.id('e1')],
    );
  });

  testWidgets('a Chart on a row’s Page runs from and to the dates of the row', (
    tester,
  ) async {
    final kit = TicketKit();
    await kit.showTickets(tester);
    await kit.openRow(tester, kit.tickets, 't1');
    final chart = await kit.workspace.apply(
      mutation(.addChartBlock, page: kit.pageOf('t1')),
    );
    await kit.workspace.apply(
      mutation(
        .setChart,
        page: kit.pageOf('t1'),
        block: chart.block,
        chart: BridgeChartSetup(
          kind: .line,
          table: kit.tickets,
          value: .count,
          unit: .day,
          overTime: true,
        ),
      ),
    );
    await tester.pumpAndSettle();
    await tap(tester, find.byKey(const Key('chart data')));
    await tap(tester, find.byKey(const Key('chart To')));
    await tap(tester, find.text('Due of this row'));
    final asked = query(.chart, page: kit.pageOf('t1'), block: chart.block);
    final drawn = kit.core.now((bridge) => bridge.query(query: asked)).chart!;
    expect(drawn.setup.to?.field, kit.id('due'));
    expectOne(find.text('Due of this row'));
  });

  testWidgets('the sidebar selects the Table of an open row and counts what is '
      'to review in it', (tester) async {
    final kit = TicketKit();
    await kit.showTickets(tester);
    final page = kit.pageOf('t1');
    await kit.openRow(tester, kit.tickets, 't1');
    kit.core
      ..allowAgent()
      ..agent('app new', {'page': page, 'name': 'Export'});
    await tester.pumpAndSettle();
    final explorer = find.byType(Explorer);
    expectOne(
      inside(explorer, find.byKey(ValueKey('review count ${kit.tickets}'))),
    );
    expectNone(inside(explorer, find.text('CSV export breaks')));
  });

  testWidgets('⌘K finds a row’s Page by its text and names its Table', (
    tester,
  ) async {
    final kit = TicketKit();
    await kit.showTickets(tester, written: {'t1': 'Semicolon separated'});
    await chord(tester, .metaLeft, .keyK);
    final bar = find.byKey(const Key('command center'));
    await tester.enterText(
      inside(bar, find.byType(TextField)).first,
      'semicolon',
    );
    await tester.pump(const Duration(milliseconds: 200));
    await tester.pumpAndSettle();
    expectOne(inside(bar, find.textContaining('in Tickets')));
    await tap(tester, inside(bar, find.text('CSV export breaks')).first);
    expect(kit.workspace.open.value?.row, kit.id('t1'));
  });

  testWidgets('deleting a Table says how many of its rows have a Page', (
    tester,
  ) async {
    final kit = TicketKit();
    await kit.showTickets(tester, written: {'t1': 'Steps to see it'});
    kit.workspace.openTable(kit.tickets);
    await tester.pumpAndSettle();
    await tap(tester, find.byKey(const Key('table actions')));
    await tap(tester, find.text('Delete Table…'));
    expectOne(
      find.textContaining('Its 2 rows go with it, 1 of them with a Page'),
    );
  });
}
