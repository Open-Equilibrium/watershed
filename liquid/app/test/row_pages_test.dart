import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/rust/api/history.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/workspace/explorer.dart';
import 'package:liquid/src/workspace/row_fields.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'focus_kit.dart';
import 'page_kit.dart';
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
    final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
    await mouse.addPointer(location: const Offset(1300, 850));
    addTearDown(mouse.removePointer);
    expectNone(find.byKey(const Key('open row')));
    await mouse.moveTo(tester.getCenter(kit.gridCell('t2', 'title')));
    await tester.pumpAndSettle();
    final written = kit.fake.applied.length;
    await tap(tester, find.byKey(const Key('open row')));

    expect(kit.titleShown(tester), 'Quotes are lost');
    expectOne(inside(_header, find.text('Tickets')));
    expectOne(find.text('Status'));
    expectOne(sectionText('Type to write, or / for Blocks.'));
    expect(kit.fake.applied.length, written);
    expect(kit.fake.rowWritten('t2'), isFalse);

    await place(tester, 0, (para: 0, offset: 0));
    await typeIn(tester, 'A');
    expect(kit.fake.rowWritten('t2'), isTrue);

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
    await key(tester, LogicalKeyboardKey.space);
    expect(kit.titleShown(tester), 'Quotes are lost');

    await chord(
      tester,
      LogicalKeyboardKey.metaLeft,
      LogicalKeyboardKey.bracketLeft,
    );
    expect(kit.workspace.open.value?.page, kit.page);
    await chord(tester, LogicalKeyboardKey.metaLeft, LogicalKeyboardKey.enter);
    expect(kit.workspace.open.value?.row, 't2');
    await chord(tester, LogicalKeyboardKey.metaLeft, LogicalKeyboardKey.keyW);
    expect(kit.workspace.open.value?.page, kit.page);
  });

  testWidgets('a row that is found late does not open over what came next', (
    tester,
  ) async {
    final kit = TicketKit();
    await kit.showTickets(tester);
    final here = kit.workspace.open.value;
    final late = kit.workspace.openRow(kit.tickets, 't1');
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
    final kit = PageKit();
    await kit.show(tester, [TablePart(expenses)]);
    await tap(tester, find.byKey(const ValueKey('cell r2 paid')));
    await key(tester, LogicalKeyboardKey.space);
    expect(kit.workspace.open.value?.rowOf, isNull);
  });

  testWidgets('the row menu opens the row here or in a new tab', (
    tester,
  ) async {
    final kit = TicketKit();
    await kit.showTickets(tester);
    final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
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
    expect(kit.applied(BridgeMutationKind.setCell), isEmpty);
    await key(tester, LogicalKeyboardKey.enter);
    final set = kit.applied(BridgeMutationKind.setCell).single;
    expect(
      (set.block, set.row, set.field, set.cell?.text),
      (kit.tickets, 't1', 'title', 'CSV export fails'),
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
    await key(tester, LogicalKeyboardKey.arrowDown);
    await typeIn(tester, 'Every export opens');
    expect(kit.fake.textsOf(kit.pageOf('e1')), ['Every export opens']);
  });

  testWidgets('an unwritten Page starts from a template', (tester) async {
    final kit = TicketKit();
    await kit.showTickets(tester);
    await kit.workspace.duplicatePage(kit.page, template: true);
    await tester.pumpAndSettle();
    final (_, template) = kit.workspace.templates.single;
    await kit.openRow(tester, kit.tickets, 't1');
    await tap(tester, find.byKey(ValueKey('start from ${template.id}')));
    expect(kit.fake.inserted.single, (kit.pageOf('t1'), null, template.id));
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
    expect(kit.applied(BridgeMutationKind.removeRow).single.row, 't1');
    expectOne(find.textContaining('Deleted “CSV export breaks” with its Page'));
    await tap(tester, find.byKey(const Key('status undo')));
    expect(kit.fake.undos, 1);
  });

  testWidgets('a row whose Page is read elsewhere names the readers before it '
      'is deleted', (tester) async {
    final kit = TicketKit();
    await kit.showTickets(tester, written: {'t1': 'Steps to see it'});
    kit.fake.dependents['t1'] = [
      const BridgeDependent(
        kind: BridgeDependentKind.calculation,
        name: 'Costs',
      ),
    ];
    await kit.openRow(tester, kit.tickets, 't1');
    await tap(tester, find.byKey(const Key('page menu')));
    await tap(tester, find.byKey(const Key('delete row')));
    expectOne(find.textContaining('Costs'));
    expect(kit.applied(BridgeMutationKind.removeRow), isEmpty);
    await tap(tester, find.text('Delete row').last);
    expect(kit.applied(BridgeMutationKind.removeRow).single.row, 't1');
  });

  testWidgets('a row deleted elsewhere closes its Page, which then says so', (
    tester,
  ) async {
    final kit = TicketKit();
    await kit.showTickets(tester);
    await kit.openRow(tester, kit.tickets, 't1');
    await kit.fake.apply(
      mutation: mutation(
        BridgeMutationKind.removeRow,
        block: kit.tickets,
        row: 't1',
      ),
    );
    await tester.pumpAndSettle();
    expect(kit.workspace.open.value, isNull);

    kit.workspace.open.value = OpenPage.rowPage(
      kit.fake.areas.first.id,
      kit.pageOf('t1'),
      table: kit.tickets,
      row: 't1',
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
        area: kit.fake.areas.first.id,
        table: kit.tickets,
        row: 't1',
        title: 'CSV export breaks',
        written: false,
      ),
    );
    await tester.pumpAndSettle();
    await kit.fake.apply(
      mutation: mutation(
        BridgeMutationKind.setCell,
        block: kit.tickets,
        row: 't1',
        field: 'title',
        cell: cell(BridgeCellKind.text, text: 'CSV export fails'),
      ),
    );
    await tester.pumpAndSettle();
    expect(kit.workspace.rowPages[page]?.title, 'CSV export fails');
    await kit.fake.apply(
      mutation: mutation(
        BridgeMutationKind.removeRow,
        block: kit.tickets,
        row: 't1',
      ),
    );
    await tester.pumpAndSettle();
    expect(kit.workspace.rowPages.gone(page), isTrue);
    expect(kit.workspace.open.value, isNull);
  });

  testWidgets('a recent row that is gone is not asked for again', (
    tester,
  ) async {
    final kit = TicketKit();
    await kit.showTickets(tester);
    final gone = await kit.workspace.rowPages.read(
      kit.tickets,
      'old',
      page: 'page of old',
    );
    expect(gone, isNull);
    expect(kit.workspace.rowPages.gone('page of old'), isTrue);
  });

  testWidgets('Restore asks for text or fields only when both differ', (
    tester,
  ) async {
    final kit = TicketKit();
    await kit.showTickets(tester, written: {'t1': 'Steps to see it'});
    final page = kit.pageOf('t1');
    final now = DateTime.now().millisecondsSinceEpoch;
    const you = BridgeActor(kind: BridgeActorKind.person, id: 'you');
    kit.fake.versionsOf[page] = [
      BridgeVersion(after: 'v3', at: now, actor: you, savePoint: false),
      BridgeVersion(after: 'v2', at: now - 1000, actor: you, savePoint: false),
      BridgeVersion(after: 'v1', at: now - 2000, actor: you, savePoint: true),
    ];
    kit.fake.rowVersions
      ..['v2'] = const BridgeRowVersion(text: false, fields: true)
      ..['v1'] = const BridgeRowVersion(text: true, fields: true);
    await kit.openRow(tester, kit.tickets, 't1');
    Future<void> loaded() async {
      await tester.pump(const Duration(milliseconds: 300));
      await tester.pumpAndSettle();
    }

    await tap(tester, find.byTooltip('Page history'));
    await loaded();
    final history = find.byKey(const Key('page history'));
    expectOne(inside(history, find.text('Status')));

    await tap(tester, inside(history, find.text('You')).at(1));
    await loaded();
    await tap(tester, inside(history, find.text('Restore version')));
    expect(kit.fake.restoredFields, [(page, 'v2')]);

    await loaded();
    await tap(tester, inside(history, find.text('Save point')));
    await loaded();
    await tap(tester, inside(history, find.text('Restore version')));
    await tap(tester, find.text('Restore text'));
    expect(kit.fake.restored, [(page, 'v1')]);
    expect(kit.fake.restoredFields, hasLength(1));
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
      layout: BridgeLayout.board,
      written: {'t1': 'Steps to see it'},
    );
    final card = find.byKey(const Key('board card'));
    expectOne(rowPageMark);
    await tap(tester, card.first);
    expectOne(inside(popover, find.text('Steps to see it')));
    await tap(tester, inside(popover, find.byKey(const Key('open as page'))));
    expect(kit.titleShown(tester), 'CSV export breaks');

    kit.workspace.open.value = OpenPage(kit.fake.areas.first.id, kit.page);
    await tester.pumpAndSettle();
    await tap(tester, card.at(1));
    await tap(tester, inside(popover, find.text('Type to write.')));
    expect(kit.titleShown(tester), 'Quotes are lost');
    await typeIn(tester, 'Seen on import');
    expect(kit.fake.textsOf(kit.pageOf('t2')), ['Seen on import']);
  });

  testWidgets('Tab reaches a card, ⏎ opens it, Esc returns to it and ⌘⏎ opens '
      'the Page', (tester) async {
    final semantics = tester.ensureSemantics();
    final kit = TicketKit();
    await kit.showTickets(
      tester,
      layout: BridgeLayout.board,
      written: {'t2': 'Seen on import'},
    );
    expectOne(find.bySemanticsLabel(RegExp('^Quotes are lost, has a Page')));
    final card = find.byKey(const Key('board card')).at(1);
    await tabTo(tester, card);
    await key(tester, LogicalKeyboardKey.enter);
    expectOne(popover);
    await key(tester, LogicalKeyboardKey.escape);
    expectNone(popover);
    await chord(tester, LogicalKeyboardKey.metaLeft, LogicalKeyboardKey.enter);
    expect(kit.titleShown(tester), 'Quotes are lost');
    semantics.dispose();
  });

  testWidgets('a day’s entry shows the mark of its row’s Page', (tester) async {
    final kit = TicketKit();
    await kit.showTickets(
      tester,
      layout: BridgeLayout.calendar,
      written: {'t1': 'Steps to see it'},
    );
    final view = kit.fake.views[kit.page]!.first;
    await kit.workspace.apply(
      mutation(
        BridgeMutationKind.setTabDate,
        page: kit.page,
        view: view.id,
        tab: view.tabs.first.id,
        field: 'due',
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
    final link = find.byKey(const ValueKey('linked e1'));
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
        BridgeMutationKind.addTableView,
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
      kit.fake.views[page]!.single.tabs.first.filters.single.matches,
      BridgeMatch.thisRow,
    );
    await key(tester, LogicalKeyboardKey.escape);
    expectOne(find.text('Epic is this row'));
    expectNone(find.text('Quotes are lost'));
    expectOne(find.text('CSV export breaks'));

    await tap(tester, find.text('New').last);
    final link = kit.applied(BridgeMutationKind.linkRow).single;
    expect((link.block, link.field, link.link), (kit.tickets, 'epic', 'e1'));
  });

  testWidgets('the sidebar selects the Table of an open row and counts what is '
      'to review in it', (tester) async {
    final kit = TicketKit();
    await kit.showTickets(tester);
    await kit.openRow(tester, kit.tickets, 't1');
    kit.fake.pending.add(
      BridgePending(
        action: 'a1',
        at: DateTime.now().millisecondsSinceEpoch,
        actor: const BridgeActor(kind: BridgeActorKind.agent, id: 'writer'),
        title: 'Added a Text Block',
        pages: const [],
        tables: [kit.tickets],
      ),
    );
    kit.fake.announce(const BridgeResource(kind: BridgeResourceKind.reviews));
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
    await chord(tester, LogicalKeyboardKey.metaLeft, LogicalKeyboardKey.keyK);
    final bar = find.byKey(const Key('command center'));
    await tester.enterText(
      inside(bar, find.byType(TextField)).first,
      'semicolon',
    );
    await tester.pump(const Duration(milliseconds: 200));
    await tester.pumpAndSettle();
    expectOne(inside(bar, find.textContaining('in Tickets')));
    await tap(tester, inside(bar, find.text('CSV export breaks')).first);
    expect(kit.workspace.open.value?.row, 't1');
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
