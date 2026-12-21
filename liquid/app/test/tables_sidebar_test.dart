import 'dart:async';
import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/settings_file.dart';
import 'package:liquid/src/workspace/explorer.dart';
import 'package:liquid/src/workspace/table_page.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'fake_workspace.dart';
import 'focus_kit.dart';
import 'page_kit.dart';

void main() {
  final kit = PageKit();

  final rows = expenseRows;

  Finder inSidebar(Finder finder) => inside(find.byType(Explorer), finder);
  Finder onTablePage(Finder finder) => inside(find.byType(TablePage), finder);

  testWidgets('on a Table\'s page, sorting and search change nothing saved', (
    tester,
  ) async {
    await kit.show(tester, [TablePart(rows)]);
    await tap(tester, inSidebar(find.text('Expenses')));
    final written = kit.fake.applied.length;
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
    expect(kit.fake.applied.length, written);
  });

  testWidgets('a Table is renamed on its page, for all its Views', (
    tester,
  ) async {
    await kit.show(tester, [TablePart(rows)]);
    await tap(tester, inSidebar(find.text('Expenses')));
    await tap(tester, find.byKey(const Key('table page name')));
    expectOne(find.text('Renames the Table in its View'));
    await typeInto(tester, find.byKey(const Key('table page name')), 'Costs');
    expect(kit.fake.tables.single.name, 'Costs');
    expectOne(inSidebar(find.text('Costs')));
    expect(
      kit.fake.views[kit.page]!.single.title,
      'Expenses',
      reason: 'the View keeps its own title',
    );
  });

  testWidgets('a Table takes an icon beside its title and in Tables, and loses '
      'it on Remove', (tester) async {
    await kit.show(tester, [TablePart(rows)]);
    await tap(tester, inSidebar(find.text('Expenses')));
    await tap(tester, find.byKey(const Key('add page icon')));
    await tap(tester, find.text('💰').last);
    expect(kit.fake.tables.single.icon, '💰');
    expectOne(inSidebar(find.text('💰')));
    expectOne(onTablePage(find.text('💰')));

    await tap(tester, find.byKey(const Key('page icon')));
    await tap(tester, find.text('Remove'));
    expect(kit.fake.tables.single.icon, '');
    expectNone(inSidebar(find.text('💰')));
    expectNone(onTablePage(find.text('💰')));
  });

  testWidgets('Delete Table… opens at once and fills when the rows answer', (
    tester,
  ) async {
    await kit.show(tester, [TablePart(rows)]);
    await tap(tester, inSidebar(find.text('Expenses')));
    await tap(tester, find.byKey(const Key('table actions')));
    kit.fake.deferReads(BridgeQueryKind.rows);
    await tester.tap(find.text('Delete Table…'));
    await tester.pump();
    expectOne(find.text('Delete the Table “Expenses”?'));
    expectNone(find.textContaining('go with it'));
    kit.fake.resumeReads();
    await tester.pumpAndSettle();
    expectOne(find.textContaining('go with it'));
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
    expect(kit.fake.tables, hasLength(1));
    await tap(tester, find.byKey(const Key('table actions')));
    await tap(tester, find.text('Delete Table…'));
    await tap(tester, find.widgetWithText(InkWell, 'Delete Table'));
    expect(kit.fake.tables, isEmpty);
    expect(kit.workspace.open.value?.page, kit.page);
  });

  testWidgets('＋ in Tables makes a Table in the open Page\'s area', (
    tester,
  ) async {
    await kit.show(tester, []);
    await tap(tester, find.byTooltip('New Table'));
    final made = kit.fake.tables.single;
    expect(made.area, kit.workspace.areas.value.single.id);
    expect(kit.workspace.open.value?.table, made.id);
  });

  testWidgets(
    'a new Table shows no read banner while its creation is pending',
    (tester) async {
      await kit.show(tester, []);
      final gate = kit.fake.gate = Completer<void>();
      kit.fake.gatedKinds = {BridgeMutationKind.createTable};
      await tap(tester, find.byTooltip('New Table'));
      expectOne(find.byType(TablePage));
      expectNone(find.textContaining('could not read the Workspace'));
      gate.complete();
      await tester.pumpAndSettle();
      expectNone(find.textContaining('could not read the Workspace'));
      expect(kit.fake.tables, hasLength(1));
    },
  );

  test('folded sections are kept on this device', () async {
    final dir = await Directory.systemTemp.createTemp('liquid-sidebar');
    addTearDown(() => dir.delete(recursive: true));
    final file = SettingsFile(File('${dir.path}/sidebar.json'));
    final fake = FakeWorkspace();
    final first = WorkspaceState(fake, layout: file);
    await first.start();
    first.toggleFold('tables');
    await first.layoutSaved;
    await first.dispose();
    final again = WorkspaceState(fake, layout: file);
    await again.start();
    expect(again.folded.value, {'tables'});
    await again.dispose();
  });
}
