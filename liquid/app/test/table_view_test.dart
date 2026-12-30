import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/database.dart';

import 'core_kit.dart';
import 'focus_kit.dart';

void main() {
  final kit = CoreKit();
  List<Completer<void>> holdDatabaseReads() {
    kit.core.deferredKinds = {.database};
    return kit.core.deferred = [];
  }

  final newRow = kit.inTable(find.text('New'));

  Future<void> releaseReads(
    WidgetTester tester,
    List<Completer<void>> reads,
  ) async {
    kit.core.deferredKinds = {};
    for (final read in reads) {
      read.complete();
    }
    await tester.pumpAndSettle();
  }

  final addField = kit.inTable(find.byKey(const Key('add field')));

  List<BridgeField> shownFields() =>
      kit.core.database(kit.views.single.block).fields;

  testWidgets(
    'a Table without fields still shows its rows and offers + to add one',
    (tester) async {
      await kit.show(tester, [TablePart(expenses)]);
      for (final field in shownFields()) {
        kit.change(
          mutation(
            .removeField,
            block: kit.views.single.block,
            field: field.id,
          ),
        );
      }
      await tester.pumpAndSettle();
      expect(tester.takeException(), isNull);
      expectOne(kit.inTable(find.text('Expenses')));
      expectOne(kit.inTable(find.text('2 rows')));
      await tap(tester, addField);
      await key(tester, .enter);
      expect(shownFields(), hasLength(1));
      expectOne(kit.inTable(find.text('Column 1')));
    },
  );

  testWidgets(
    'a field or a row removed before its read leaves + and + New working',
    (tester) async {
      await kit.show(tester, [TablePart(expenses)]);
      final table = kit.views.single.block;
      final reads = holdDatabaseReads();
      Future<void> add() async {
        await tap(tester, addField);
        await key(tester, .enter);
      }

      await add();
      kit.change(
        mutation(.removeField, block: table, field: shownFields().last.id),
      );
      await tester.pump();
      await releaseReads(tester, reads);
      await add();
      expect(kit.workspace.problem.value, isNull);
      expect(shownFields(), hasLength(6));

      void removeLast() => kit.change(
        mutation(.removeRow, block: table, row: kit.core.rowsOf(table).last.id),
      );
      final rowReads = holdDatabaseReads();
      await tap(tester, newRow);
      await tester.pump();
      removeLast();
      await releaseReads(tester, rowReads);
      expectOne(kit.inTable(find.text('2 rows')));
      removeLast();
      await tester.pumpAndSettle();
      await tap(tester, newRow);
      expect(kit.workspace.problem.value, isNull);
      expect(kit.core.rowsOf(table), hasLength(2));
    },
  );
}
