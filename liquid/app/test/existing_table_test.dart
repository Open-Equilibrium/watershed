import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/workspace/table_cells.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'fake_workspace.dart';
import 'focus_kit.dart';
import 'page_kit.dart';

void main() {
  final kit = PageKit();

  Future<String> secondPage() async {
    final made = await kit.workspace.apply(
      mutation(
        BridgeMutationKind.createPage,
        area: kit.workspace.areas.value.single.id,
        text: 'Review',
      ),
    );
    return made.page!;
  }

  Future<void> addTable(WidgetTester tester, String name) async {
    await kit.workspace.apply(
      mutation(
        BridgeMutationKind.createTable,
        area: kit.workspace.areas.value.single.id,
        text: name,
      ),
    );
    await tester.pumpAndSettle();
  }

  Future<void> slash(WidgetTester tester, String command) async {
    await tester.tap(section(0));
    await tester.pump();
    for (final typed in ['/', '/$command']) {
      tester.testTextInput.updateEditingValue(
        TextEditingValue(
          text: typed,
          selection: TextSelection.collapsed(offset: typed.length),
        ),
      );
      await tester.pumpAndSettle();
    }
    await key(tester, LogicalKeyboardKey.enter);
  }

  testWidgets('a Table with Views offers their tabs to copy; ↑↓ and ⏎ choose '
      'one', (tester) async {
    await kit.show(tester, [const TextPart('')]);
    final review = await secondPage();
    await addTable(tester, 'Expenses');
    final expenses = kit.fake.tables.single.id;
    const sort = BridgeSort(field: 'amount', descending: true);
    await kit.workspace.apply(
      mutation(
        BridgeMutationKind.addTableView,
        page: review,
        block: expenses,
        text: 'Big costs',
        tabs: [
          tabOf(BridgeLayout.table, name: 'By amount', sorts: [sort]),
        ],
      ),
    );
    await slash(tester, 'table');
    await key(tester, LogicalKeyboardKey.arrowDown);
    await key(tester, LogicalKeyboardKey.enter);
    expectOne(find.text('Add a View of “Expenses”'));
    await key(tester, LogicalKeyboardKey.arrowDown);
    await key(tester, LogicalKeyboardKey.enter);
    final added = kit.applied(BridgeMutationKind.addTableView).last;
    expect(added.block, expenses);
    expect(
      [for (final tab in added.tabs) (tab.name, tab.sorts.single)],
      [('By amount', sort)],
    );
  });

  testWidgets('a Table without Views picked from / opens Add a View at once '
      'and adds its first View without asking, and the View takes the caret', (
    tester,
  ) async {
    await kit.show(tester, [const TextPart('')]);
    await addTable(tester, 'Expenses');
    kit.fake.deferReads(BridgeQueryKind.tableViews);
    await slash(tester, 'table');
    await key(tester, LogicalKeyboardKey.arrowDown);
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pump();
    expectOne(find.text('Add a View of “Expenses”'));
    kit.fake.deferred!.single.complete();
    await tester.pumpAndSettle();
    expectNone(find.text('Add a View of “Expenses”'));
    expect(kit.applied(BridgeMutationKind.addTableView), hasLength(1));
    expect(FocusManager.instance.primaryFocus?.debugLabel, 'View title');
  });

  testWidgets('a Table with Views picked from / lists those Views when they '
      'answer', (tester) async {
    await kit.show(tester, [const TextPart('')]);
    await addTable(tester, 'Expenses');
    final expenses = kit.fake.tables.single.id;
    await kit.workspace.apply(
      mutation(
        BridgeMutationKind.addTableView,
        page: kit.page,
        block: expenses,
        text: 'Big costs',
        tabs: [tabOf(BridgeLayout.table, name: 'By amount')],
      ),
    );
    kit.fake.deferReads(BridgeQueryKind.tableViews);
    await slash(tester, 'table');
    await key(tester, LogicalKeyboardKey.arrowDown);
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pump();
    expectNone(find.text('Or copy the tabs of'));
    kit.fake.resumeReads();
    await tester.pumpAndSettle();
    expectOne(find.text('Or copy the tabs of'));
    await key(tester, LogicalKeyboardKey.enter);
    expect(kit.applied(BridgeMutationKind.addTableView), hasLength(2));
  });

  testWidgets('Tables… in a View\'s actions points it at another Table, '
      'marking the current one', (tester) async {
    await kit.show(tester, [TablePart(expenses)]);
    final table = kit.fake.tables.single.id;
    await addTable(tester, 'Trips');
    final trips = kit.fake.tables.last.id;
    await tap(tester, find.byKey(const Key('view actions')));
    await tap(tester, find.text('Tables…'));
    expectOne(find.byKey(const Key('view tables')));
    CellCheckbox mark(String table) => tester.widget(
      inside(find.byKey(Key('choose $table')), find.byType(CellCheckbox)),
    );
    expect((mark(table).checked, mark(trips).checked), (true, false));
    await tap(tester, find.byKey(Key('choose $table')));
    await tap(tester, find.byKey(Key('choose $trips')));
    await tap(tester, find.text('Show 0 rows'));
    final changed = kit.applied(BridgeMutationKind.setViewTables).single;
    expect(changed.page, kit.page);
    expect(changed.tables, [trips]);
    expect(
      kit.fake.views[kit.page]!.where((view) => view.block == trips),
      hasLength(1),
    );
    expectOne(find.textContaining('Table: Trips'));
  });

  testWidgets('/app opens the App picker, and ⏎ there adds the App as a View '
      'of this Page', (tester) async {
    await kit.show(tester, [
      const TextPart('Plan'),
      const AppPart('Fitness overview'),
    ]);
    final app = kit.fake.apps.single.id;
    await slash(tester, 'app');
    expectOne(find.byKey(const Key('app picker')));
    expectNone(find.text('New App'));
    await key(tester, LogicalKeyboardKey.enter);
    final added = kit.applied(BridgeMutationKind.addAppView).single;
    expect(
      (added.page, added.block, added.text),
      (kit.page, app, 'Fitness overview'),
    );
  });
}
