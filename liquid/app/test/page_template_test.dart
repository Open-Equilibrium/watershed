import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/menu.dart';
import 'package:liquid/src/rust/api/workspace.dart';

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

  testWidgets('the Page template of a Table comes first under “Start from”, '
      'and the Page stays empty until it is taken', (tester) async {
    await begin(tester);
    for (final title in ['A call', 'Bug', 'Contract']) {
      await made(
        mutation(.createPageFrom, area: area, template: template, text: title),
      ).then((page) async {
        final own = await made(mutation(.duplicatePage, page: page, on: true));
        kit.change(mutation(.renamePage, page: own, text: title));
      });
    }
    await tester.pumpAndSettle();
    await menu(tester);
    expectOne(find.text('None'));
    await key(tester, .escape);
    await choose(tester, template);
    await tap(tester, find.byKey(const Key('table actions')));
    expectOne(inside(find.byType(Menu), find.text('Report')));
    await key(tester, .escape);

    final written = kit.core.applied.length;
    await kit.openRow(tester, kit.tickets, 't2');
    expectNone(sectionText('Steps to repeat'));
    expect(kit.core.viewsOf(kit.pageOf('t2')), isEmpty);
    expect(kit.core.applied.length, written);
    final first = find.byKey(ValueKey('start from $template'));
    final offered = tester
        .widgetList<SecondaryButton>(find.byType(SecondaryButton))
        .map((button) => button.label);
    expect(offered, ['Report', 'A call', 'Bug']);

    await tap(tester, first);
    expectOne(sectionText('Steps to repeat'));
    expect(kit.placeOf('t2').written, isTrue);
    await kit.workspace.undo();
    await tester.pumpAndSettle();
    expectNone(sectionText('Steps to repeat'));
    expect(kit.placeOf('t2').written, isFalse);
    expectOne(first);
  });

  testWidgets('the menu says where a template of another Area lies, and that '
      'it was deleted', (tester) async {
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
    expectOne(inside(find.byType(Menu), find.text('Deleted')));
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
