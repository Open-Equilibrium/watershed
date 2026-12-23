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
    kit.change(
      mutation(
        .setCell,
        block: kit.core.tables.single.id,
        row: kit.id(expenses.first.id),
        field: effort,
        cell: cell(.number, number: 3),
      ),
    );
    await tester.pumpAndSettle();
    final revert = find.byKey(const Key('review revert'));
    await tap(tester, revert);
    expectOne(find.text('Revert the field “Effort”?'));
    expectOne(
      find.text(
        'You filled in 1 value since Tide added it. '
        'They leave the Table with the field.',
      ),
    );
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
}
