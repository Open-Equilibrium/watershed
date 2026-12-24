import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/menu.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'core_kit.dart';
import 'focus_kit.dart';
import 'row_pages_kit.dart';

void main() {
  late TicketKit kit;
  late String area;
  late String template;

  Future<String> made(BridgeMutation change) async =>
      (await kit.workspace.apply(change)).page!;

  Future<void> begin(WidgetTester tester) async {
    kit = TicketKit();
    await kit.showTickets(tester);
    area = kit.workspace.areaOfPage(kit.page)!;
    final page = await made(
      mutation(.createPage, area: area, text: 'Ticket notes'),
    );
    kit.change(mutation(.addSection, page: page, text: 'Steps to repeat'));
    template = await made(mutation(.duplicatePage, page: page, on: true));
    kit.change(mutation(.renamePage, page: template, text: 'Report'));
    await tester.pumpAndSettle();
  }

  Future<void> menu(WidgetTester tester) async {
    kit.workspace.openTable(kit.tickets);
    await tester.pumpAndSettle();
    await tap(tester, find.byKey(const Key('table actions')));
  }

  Future<void> choose(WidgetTester tester, String choice) async {
    await menu(tester);
    await tap(tester, find.text('Page template'));
    await tap(tester, find.byKey(Key('page template $choice')));
  }

  testWidgets('the menu of a Table sets its Page template, and a row nobody '
      'has written on shows it without a write until somebody types', (
    tester,
  ) async {
    await begin(tester);
    await menu(tester);
    expectOne(find.text('None'));
    await tap(tester, find.text('Page template'));
    await tap(tester, find.byKey(Key('page template $template')));
    await tap(tester, find.byKey(const Key('table actions')));
    expectOne(inside(find.byType(Menu), find.text('Report')));
    await key(tester, .escape);

    final written = kit.core.applied.length;
    await kit.openRow(tester, kit.tickets, 't2');
    expectOne(sectionText('Steps to repeat'));
    expect(kit.core.applied.length, written);
    expect(kit.placeOf('t2').written, isFalse);

    kit.change(mutation(.addSection, page: template, text: 'Seen on'));
    await tester.pumpAndSettle();
    expectOne(sectionText('Seen on'));

    await place(tester, 0, (para: 0, offset: 0));
    await typeIn(tester, 'A');
    expect(kit.placeOf('t2').written, isTrue);
    expect(kit.placeOf('t1').written, isFalse);
    kit.change(mutation(.addSection, page: template, text: 'Later'));
    await tester.pumpAndSettle();
    expectNone(sectionText('Later'));

    await choose(tester, 'none');
    await kit.openRow(tester, kit.tickets, 't1');
    expectNone(sectionText('Steps to repeat'));
    await kit.openRow(tester, kit.tickets, 't2');
    expectOne(sectionText('ASeen on'));
    expectOne(sectionText('Steps to repeat'));
  });

  testWidgets('the menu says where a template of another Area lies, and that a '
      'deleted one leaves the Pages empty', (tester) async {
    await begin(tester);
    await choose(tester, template);
    final other = (await kit.workspace.apply(
      mutation(.createArea, text: 'Office'),
    )).area!;
    final page = await made(
      mutation(.createPage, area: other, text: 'Minutes'),
    );
    final away = await made(mutation(.duplicatePage, page: page, on: true));
    await tester.pumpAndSettle();
    await choose(tester, away);
    await tap(tester, find.byKey(const Key('table actions')));
    expectOne(find.textContaining('It lies in Office.'));
    await key(tester, .escape);

    kit.change(mutation(.deletePage, page: away));
    await tester.pumpAndSettle();
    await tap(tester, find.byKey(const Key('table actions')));
    expectOne(find.textContaining('Deleted. The Pages of rows'));
  });

  testWidgets('deleting a template names the Tables that show it', (
    tester,
  ) async {
    await begin(tester);
    await choose(tester, template);
    kit.workspace.open.value = OpenPage(area, template);
    await tester.pumpAndSettle();
    await tap(tester, find.byKey(const Key('page menu')));
    await tap(tester, find.byKey(const Key('delete page')));
    expectOne(find.textContaining('It is the Page template of Tickets.'));
    await tap(tester, find.text('Cancel'));
    expect(kit.core.pagesOf(area).map((page) => page.id), contains(template));
  });

  testWidgets('a View of the Table has the same choice, and a View over '
      'several Tables has none', (tester) async {
    await begin(tester);
    await tap(tester, find.byKey(const Key('view actions')).first);
    await tap(tester, find.text('Page template'));
    await tap(tester, find.byKey(Key('page template $template')));
    expect(kit.core.database(kit.tickets).pageTemplate, template);

    kit.change(
      mutation(
        .setViewTables,
        page: kit.page,
        view: kit.views.first.id,
        tables: [kit.tickets, kit.epics],
      ),
    );
    await tester.pumpAndSettle();
    await tap(tester, find.byKey(const Key('view actions')).first);
    expectNone(find.text('Page template'));
  });
}
