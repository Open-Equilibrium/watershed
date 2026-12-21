import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/rust/api/workspace.dart';

import 'focus_kit.dart';
import 'page_kit.dart';

void main() {
  final kit = PageKit();

  final addField = kit.inTable(find.byKey(const Key('add field')));
  final newRow = kit.inTable(find.text('New'));

  List<BridgeField> shownFields() =>
      kit.fake.databases[kit.fake.views[kit.page]!.single.block]!.fields;

  Future<void> openPanel(WidgetTester tester) => tap(tester, addField);

  List<Completer<void>> holdDatabaseReads() {
    kit.fake.deferredKinds = {BridgeQueryKind.database};
    return kit.fake.deferred = [];
  }

  Future<void> releaseReads(
    WidgetTester tester,
    List<Completer<void>> reads,
  ) async {
    kit.fake.deferred = null;
    for (final read in reads) {
      read.complete();
    }
    await tester.pumpAndSettle();
  }

  for (final other in [TablePart(expenses), const UnknownPart()]) {
    final name = other is TablePart ? 'a Table' : 'a placeholder';

    testWidgets('the caret passes $name, and ⌫ below it joins nothing', (
      tester,
    ) async {
      await kit.show(tester, [
        const TextPart('Above'),
        other,
        const TextPart('Below'),
      ]);
      await tester.tap(section(1));
      await tester.pump();
      await place(tester, 1, (para: 0, offset: 0));
      await key(tester, LogicalKeyboardKey.arrowUp);
      expect(editorOf(tester, 0).focus.hasFocus, isTrue);
      expect(editorOf(tester, 0).caret, (para: 0, offset: 5));

      await key(tester, LogicalKeyboardKey.arrowRight);
      expect(editorOf(tester, 1).focus.hasFocus, isTrue);
      expect(editorOf(tester, 1).caret, (para: 0, offset: 0));

      await key(tester, LogicalKeyboardKey.backspace);
      expect(kit.fake.textsOf(kit.page), ['Above', 'Below']);
      expect(kit.applied(BridgeMutationKind.joinSection), isEmpty);
      expect(kit.workspace.problem.value, isNull);
      expect(editorOf(tester, 1).focus.hasFocus, isTrue);
    });
  }

  testWidgets(
    'a Table without fields still shows its rows and offers + to add one',
    (tester) async {
      await kit.show(tester, [TablePart(expenses, fields: const [])]);
      expect(tester.takeException(), isNull);
      expect(kit.inTable(find.text('Expenses')), findsOneWidget);
      expect(kit.inTable(find.text('2 rows')), findsOneWidget);
      await openPanel(tester);
      await key(tester, LogicalKeyboardKey.enter);
      expect(kit.applied(BridgeMutationKind.addField).single.last, isTrue);
      expect(kit.inTable(find.text('Text')), findsOneWidget);
    },
  );

  testWidgets(
    'a field or a row removed before its read leaves + and + New working',
    (tester) async {
      await kit.show(tester, [TablePart(expenses)]);
      final table = kit.fake.views[kit.page]!.single.block;
      final reads = holdDatabaseReads();
      Future<void> add() async {
        await openPanel(tester);
        await key(tester, LogicalKeyboardKey.enter);
      }

      await add();
      kit.fake.databases[table] = const BridgeDatabase(
        name: 'Expenses',
        fields: expenseFields,
      );
      kit.fake.putRows(kit.page, table, [...kit.fake.rows[table]!]);
      await tester.pump();
      await releaseReads(tester, reads);
      await add();
      expect(kit.workspace.problem.value, isNull);
      expect(shownFields(), hasLength(6));

      final rowReads = holdDatabaseReads();
      await tap(tester, newRow);
      await tester.pump();
      kit.fake.rows[table]!.removeAt(0);
      await releaseReads(tester, rowReads);
      expect(kit.inTable(find.text('2 rows')), findsOneWidget);
      kit.fake.putRows(kit.page, table, [...kit.fake.rows[table]!]);
      await tester.pumpAndSettle();
      kit.fake.putRows(kit.page, table, [kit.fake.rows[table]!.first]);
      await tester.pumpAndSettle();
      await tap(tester, newRow);
      expect(kit.workspace.problem.value, isNull);
      expect(kit.fake.rows[table], hasLength(2));
    },
  );

  testWidgets('a Block of a kind this Liquid cannot read names that kind', (
    tester,
  ) async {
    await kit.show(tester, [
      const TextPart('Above'),
      const UnknownPart('video'),
    ]);
    expect(
      find.text('This “video” Block needs a newer version of Liquid.'),
      findsOneWidget,
    );
  });
}
