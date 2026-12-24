import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'core_kit.dart';
import 'focus_kit.dart';

void main() {
  final kit = CoreKit();

  Finder mark(String kind, String id) =>
      find.byKey(ValueKey('review $kind $id'));

  String message(WidgetTester tester, Finder finder) =>
      tester.widget<Tooltip>(finder).message!;

  String field(String name) => kit.core
      .database(kit.core.tables.single.id)
      .fields
      .firstWhere((field) => field.name == name)
      .id;

  Future<void> show(WidgetTester tester) async {
    await kit.show(tester, [TablePart(expenses)]);
    kit.core.allowAgent();
  }

  void agent(String command, Map<String, Object?> args) =>
      kit.core.agent(command, {'table': kit.core.tables.single.id, ...args});

  void fill(String field, int row) => kit.change(
    mutation(
      .setCell,
      block: kit.core.tables.single.id,
      row: kit.id(expenses[row].id),
      field: field,
      cell: cell(.number, number: 3),
    ),
  );

  Finder filled(int values) => find.text(
    'You filled in $values value${values == 1 ? '' : 's'} since Tide added '
    'it. They leave the Table with the field.',
  );

  testWidgets('a new and a renamed field are marked on their name, a new '
      'option in the options of its field', (tester) async {
    await show(tester);
    agent('field add', {'name': 'Effort', 'kind': 'number'});
    agent('field set', {'field': 'Amount', 'name': 'Cost'});
    agent('option add', {'field': 'Category', 'name': 'Travel'});
    await tester.pumpAndSettle();
    final [added, renamed] = [
      for (final name in ['Effort', 'Cost']) mark('field', field(name)),
    ];
    expect(message(tester, added), startsWith('Added by Tide · Today'));
    expect(
      message(tester, renamed),
      startsWith('Renamed from Amount by Tide · Today'),
    );
    expect(mark('field', field('Category')), findsNothing);
  });

  testWidgets('Revert of an added field names what people filled in and takes '
      'it along only once confirmed', (tester) async {
    await show(tester);
    agent('field add', {'name': 'Effort', 'kind': 'number'});
    await tester.pumpAndSettle();
    final effort = field('Effort');
    fill(effort, 0);
    await tester.pumpAndSettle();
    final revert = find.byKey(const Key('review revert'));
    await tap(tester, revert);
    expectOne(find.text('Revert the field “Effort”?'));
    expectOne(filled(1));
    await tap(tester, find.text('Cancel'));
    expect(mark('field', effort), findsOneWidget);
    await tap(tester, revert);
    await tap(tester, inside(find.byType(Dialog), find.text('Revert')));
    expect(mark('field', effort), findsNothing);
    expect(
      kit.core
          .database(kit.core.tables.single.id)
          .fields
          .map((field) => field.name),
      isNot(contains('Effort')),
    );
  });

  testWidgets('Revert of an added field tells that people group by it', (
    tester,
  ) async {
    await show(tester);
    agent('field add', {'name': 'Stage', 'kind': 'select'});
    await tester.pumpAndSettle();
    final shown = kit.views.firstWhere((view) => view.kind == .database);
    kit.change(
      mutation(
        .setTabGroup,
        page: kit.page,
        view: shown.id,
        tab: shown.tabs.first.id,
        field: field('Stage'),
      ),
    );
    await tester.pumpAndSettle();
    await tap(tester, find.byKey(const Key('review revert')));
    expectOne(
      find.text(
        'You used it in 1 place since Tide added it. That place loses it.',
      ),
    );
  });

  for (final from in ['the Page', 'History']) {
    testWidgets('Revert from $from asks again when more was filled in '
        'meanwhile', (tester) async {
      await show(tester);
      agent('field add', {'name': 'Effort', 'kind': 'number'});
      await tester.pumpAndSettle();
      final effort = field('Effort');
      fill(effort, 0);
      await tester.pumpAndSettle();
      if (from == 'History') {
        await tap(tester, find.byKey(const Key('sidebar history')));
        await tap(tester, find.textContaining('Changed the fields').first);
        await tap(tester, find.text('Revert…'));
      } else {
        await tap(tester, find.byKey(const Key('review revert')));
      }
      expectOne(filled(1));
      fill(effort, 1);
      await tester.pumpAndSettle();
      final revert = inside(find.byType(Dialog).last, find.text('Revert'));
      await tap(tester, revert);
      expectOne(filled(2));
      expect(field('Effort'), effort);
      await tap(tester, revert);
      expect(filled(2), findsNothing);
      final fields = kit.core.database(kit.core.tables.single.id).fields;
      expect(fields.map((field) => field.name), isNot(contains('Effort')));
    });
  }
}
