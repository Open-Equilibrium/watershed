import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/theme/icons.dart';
import 'package:liquid/src/workspace/table_block.dart';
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

  final picker = find.byKey(const Key('table picker'));

  testWidgets('the Table picker starts on New Table, lists each Table, and '
      'typing filters them', (tester) async {
    await kit.show(tester, [const TextPart('')]);
    await addTable(tester, 'Expenses');
    await addTable(tester, 'Trips');
    await slash(tester, 'table');
    final [expenses, trips] = [for (final table in kit.fake.tables) table.id];
    expect(
      find.descendant(of: picker, matching: find.text('Existing')),
      findsOneWidget,
    );
    await key(tester, LogicalKeyboardKey.arrowDown);
    await key(tester, LogicalKeyboardKey.arrowDown);
    await key(tester, LogicalKeyboardKey.arrowDown);

    await tester.enterText(find.byKey(const Key('table search')), 'trip');
    await tester.pumpAndSettle();
    expect(find.byKey(Key('table $expenses')), findsNothing);
    await key(tester, LogicalKeyboardKey.arrowDown);
    await key(tester, LogicalKeyboardKey.enter);
    final added = kit.applied(BridgeMutationKind.addTableView).single;
    expect((added.block, added.text), (trips, 'Trips'));
  });

  testWidgets(
    'End and Home in the Table picker search move the highlight to the last and first row',
    (tester) async {
      await kit.show(tester, [const TextPart('')]);
      await addTable(tester, 'Expenses');
      await addTable(tester, 'Trips');
      await slash(tester, 'table');
      final trips = kit.fake.tables.last.id;
      await key(tester, LogicalKeyboardKey.end);
      await key(tester, LogicalKeyboardKey.enter);
      final added = kit.applied(BridgeMutationKind.addTableView).single;
      expect(added.block, trips);
    },
  );

  testWidgets(
    'Home in the Table picker search moves the highlight back to New Table',
    (tester) async {
      await kit.show(tester, [const TextPart('')]);
      await addTable(tester, 'Expenses');
      await slash(tester, 'table');
      await key(tester, LogicalKeyboardKey.end);
      await key(tester, LogicalKeyboardKey.home);
      await key(tester, LogicalKeyboardKey.enter);
      expect(
        kit.applied(BridgeMutationKind.addDatabaseBlock).single.layout,
        BridgeLayout.table,
      );
    },
  );

  testWidgets('the Table picker says No Tables yet when there are none', (
    tester,
  ) async {
    await kit.show(tester, [const TextPart('')]);
    await slash(tester, 'table');
    expect(
      find.descendant(of: picker, matching: find.text('No Tables yet')),
      findsOneWidget,
    );
  });

  testWidgets(
    'the Table picker says No results when a search matches no Table',
    (tester) async {
      await kit.show(tester, [const TextPart('')]);
      await addTable(tester, 'Trips');
      await slash(tester, 'table');
      await tester.enterText(find.byKey(const Key('table search')), 'zzz');
      await tester.pumpAndSettle();
      expect(
        find.descendant(of: picker, matching: find.text('No results')),
        findsOneWidget,
      );
    },
  );

  for (final (command, layout) in [
    ('table', BridgeLayout.table),
    ('board', BridgeLayout.board),
    ('calendar', BridgeLayout.calendar),
  ]) {
    testWidgets('/$command opens the picker, and ⏎ on New Table makes one in '
        'its layout', (tester) async {
      await kit.show(tester, [const TextPart('')]);
      await slash(tester, command);
      expect(picker, findsOneWidget);
      await key(tester, LogicalKeyboardKey.enter);
      expect(
        kit.applied(BridgeMutationKind.addDatabaseBlock).single.layout,
        layout,
      );
    });
  }

  testWidgets('a Table without a View is shown in the command\'s layout, with '
      'no step', (tester) async {
    await kit.show(tester, [const TextPart('')]);
    await addTable(tester, 'Trips');
    final trips = kit.fake.tables.single.id;
    await slash(tester, 'board');
    await key(tester, LogicalKeyboardKey.arrowDown);
    await key(tester, LogicalKeyboardKey.enter);
    expect(find.textContaining('Add a View of'), findsNothing);
    final added = kit.applied(BridgeMutationKind.addTableView).single;
    expect((added.block, added.text), (trips, 'Trips'));
    expect([for (final tab in added.tabs) tab.layout], [BridgeLayout.board]);
  });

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
    expect(find.text('Add a View of “Expenses”'), findsOneWidget);
    await key(tester, LogicalKeyboardKey.arrowDown);
    await key(tester, LogicalKeyboardKey.enter);
    final added = kit.applied(BridgeMutationKind.addTableView).last;
    expect(added.block, expenses);
    expect(
      [for (final tab in added.tabs) (tab.name, tab.sorts.single)],
      [('By amount', sort)],
    );
  });

  testWidgets('esc closes the picker without adding a View', (tester) async {
    await kit.show(tester, [const TextPart('')]);
    await slash(tester, 'table');
    expect(picker, findsOneWidget);
    await key(tester, LogicalKeyboardKey.escape);
    expect(picker, findsNothing);
    expect(
      kit.fake.applied.map((mutation) => mutation.kind),
      isNot(contains(BridgeMutationKind.addDatabaseBlock)),
    );
  });
  testWidgets('Change Table… in a View\'s actions points it at another Table, '
      'marking the current one', (tester) async {
    await kit.show(tester, [TablePart(expenses)]);
    final table = kit.fake.tables.single.id;
    await addTable(tester, 'Trips');
    final trips = kit.fake.tables.last.id;
    await tap(tester, find.byKey(const Key('view actions')));
    await tap(tester, find.text('Change Table…'));
    expect(picker, findsOneWidget);
    expect(find.byKey(const Key('new table')), findsNothing);
    expect(
      find.descendant(
        of: find.byKey(Key('table $table')),
        matching: find.byIcon(LucideIcons.check),
      ),
      findsOneWidget,
    );
    await tap(tester, find.byKey(Key('table $trips')));
    final changed = kit.applied(BridgeMutationKind.setViewTable).single;
    expect((changed.page, changed.block), (kit.page, trips));
    expect(
      kit.fake.views[kit.page]!.where((view) => view.block == trips),
      hasLength(1),
    );
    await tester.pumpAndSettle();
    expect(find.textContaining('Table: Trips'), findsOneWidget);
  });

  testWidgets('choosing the current Table in Change Table… changes nothing', (
    tester,
  ) async {
    await kit.show(tester, [TablePart(expenses)]);
    final table = kit.fake.tables.single.id;
    await tap(tester, find.byKey(const Key('view actions')));
    await tap(tester, find.text('Change Table…'));
    await tap(tester, find.byKey(Key('table $table')));
    expect(picker, findsNothing);
    expect(kit.applied(BridgeMutationKind.setViewTable), isEmpty);
  });
  testWidgets('a Table\'s icon leads its View, names it in the picker and in '
      'the Views it copies from', (tester) async {
    await kit.show(tester, [TablePart(expenses), const TextPart('')]);
    final table = kit.fake.tables.single.id;
    await kit.workspace.apply(
      mutation(BridgeMutationKind.setTableIcon, block: table, text: '💰'),
    );
    await tester.pumpAndSettle();
    expect(
      find.descendant(of: find.byType(TableBlock), matching: find.text('💰')),
      findsOneWidget,
    );
    await slash(tester, 'table');
    expect(
      find.descendant(of: picker, matching: find.text('💰')),
      findsOneWidget,
      reason: 'New Table has no icon of its own',
    );
    await key(tester, LogicalKeyboardKey.arrowDown);
    await key(tester, LogicalKeyboardKey.enter);
    expect(
      find.descendant(of: find.byType(Dialog), matching: find.text('💰')),
      findsOneWidget,
    );
  });

  testWidgets('/app opens the App picker, and ⏎ there adds the App as a View '
      'of this Page', (tester) async {
    await kit.show(tester, [
      const TextPart('Plan'),
      const AppPart('Fitness overview'),
    ]);
    final app = kit.fake.apps.single.id;
    await slash(tester, 'app');
    expect(find.byKey(const Key('app picker')), findsOneWidget);
    expect(find.text('New App'), findsNothing);
    await key(tester, LogicalKeyboardKey.enter);
    final added = kit.applied(BridgeMutationKind.addAppView).single;
    expect(
      (added.page, added.block, added.text),
      (kit.page, app, 'Fitness overview'),
    );
  });
}
