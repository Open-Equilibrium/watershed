import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/workspace/explorer.dart';
import 'package:liquid/src/workspace/table_page.dart';

import 'core_kit.dart';
import 'focus_kit.dart';

void main() {
  final kit = CoreKit();

  final rows = expenseRows;

  Finder inSidebar(Finder finder) => inside(find.byType(Explorer), finder);
  Finder onTablePage(Finder finder) => inside(find.byType(TablePage), finder);

  testWidgets('on a Table\'s page, sorting and search change nothing saved', (
    tester,
  ) async {
    await kit.show(tester, [TablePart(rows)]);
    await tap(tester, inSidebar(find.text('Expenses')));
    final written = kit.core.applied.length;
    await tap(tester, onTablePage(find.text('Amount')));
    expect(
      tester.getTopLeft(onTablePage(find.text('Groceries'))).dy,
      lessThan(tester.getTopLeft(onTablePage(find.text('Rent'))).dy),
    );
    await tester.enterText(find.byKey(const Key('table search field')), 'rent');
    await tester.pump(const Duration(milliseconds: 200));
    await tester.pumpAndSettle();
    expectNone(onTablePage(find.text('Groceries')));
    expectOne(onTablePage(find.text('1 of 3 rows')));
    expect(kit.core.applied.length, written);
  });

  testWidgets('a Table takes an icon beside its title and in Tables, and loses '
      'it on Remove', (tester) async {
    await kit.show(tester, [TablePart(rows)]);
    await tap(tester, inSidebar(find.text('Expenses')));
    await tap(tester, find.byKey(const Key('add page icon')));
    await tap(tester, find.text('💰').last);
    expect(kit.core.tables.single.icon, '💰');
    expectOne(inSidebar(find.text('💰')));
    expectOne(onTablePage(find.text('💰')));

    await tap(tester, find.byKey(const Key('page icon')));
    await tap(tester, find.text('Remove'));
    expect(kit.core.tables.single.icon, '');
    expectNone(inSidebar(find.text('💰')));
    expectNone(onTablePage(find.text('💰')));
  });

  testWidgets('Delete Table… asks, deletes, and goes back', (tester) async {
    await kit.show(tester, [TablePart(rows)]);
    await tap(tester, inSidebar(find.text('Expenses')));
    await tap(tester, find.byKey(const Key('table actions')));
    await tap(tester, find.text('Delete Table…'));
    expectOne(find.text('Delete the Table “Expenses”?'));
    expectOne(
      find.text('Its 3 rows go with it, and so do its 1 View on Untitled.'),
    );
    await tap(tester, find.text('Cancel'));
    expect(kit.core.tables, hasLength(1));
    await tap(tester, find.byKey(const Key('table actions')));
    await tap(tester, find.text('Delete Table…'));
    await tap(tester, find.widgetWithText(InkWell, 'Delete Table'));
    expect(kit.core.tables, isEmpty);
    expect(kit.workspace.open.value?.page, kit.page);

    kit.core.gate = Completer<void>();
    kit.core.gatedKinds = {.createTable};
    await tap(tester, find.byTooltip('New Table'));
    expectNone(find.textContaining('could not read the Workspace'));
    kit.core.gate!.complete();
    await tester.pumpAndSettle();
    expect(kit.workspace.open.value?.table, kit.core.tables.single.id);
  });
}
