import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/database.dart';

import 'focus_kit.dart';
import 'core_kit.dart';

void main() {
  final kit = CoreKit();

  final addField = kit.inTable(find.byKey(const Key('add field')));
  final newRow = kit.inTable(find.text('New'));

  List<BridgeField> shownFields() =>
      kit.core.database(kit.views.single.block).fields;

  Future<void> openPanel(WidgetTester tester) => tap(tester, addField);

  List<Completer<void>> holdDatabaseReads() {
    kit.core.deferredKinds = {.database};
    return kit.core.deferred = [];
  }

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
      await key(tester, .arrowUp);
      expect(editorOf(tester, 0).focus.hasFocus, isTrue);
      expect(editorOf(tester, 0).caret, (para: 0, offset: 5));

      await key(tester, .arrowRight);
      expect(editorOf(tester, 1).focus.hasFocus, isTrue);
      expect(editorOf(tester, 1).caret, (para: 0, offset: 0));

      await key(tester, .backspace);
      expect(kit.core.textsOf(kit.page), ['Above', 'Below']);
      expect(kit.applied(.joinSection), isEmpty);
      expect(kit.workspace.problem.value, isNull);
      expect(editorOf(tester, 1).focus.hasFocus, isTrue);
    });
  }

  for (final (row, name) in [('r650', 'far down'), ('gone', 'that is gone')]) {
    testWidgets('a Table opened on a row $name comes to rest', (tester) async {
      await kit.show(tester, [
        TablePart([for (var at = 0; at < 700; at++) namedRow(at)]),
      ]);
      final id = row == 'gone' ? row : kit.id(row);
      kit.core.deferReads(.rows);
      kit.workspace.openTable(kit.views.single.block, row: id);
      var rounds = 0;
      await tester.pump();
      while (kit.core.deferred!.isNotEmpty && rounds < 30) {
        rounds++;
        final reads = [...kit.core.deferred!];
        kit.core.deferred!.clear();
        for (final read in reads) {
          read.complete();
        }
        await tester.pump();
      }
      expect(rounds, lessThan(30));
      kit.core.resumeReads();
      await tester.pumpAndSettle();
      expect(
        find.text('Row 650'),
        row == 'gone' ? findsNothing : findsOneWidget,
      );
    });
  }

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
      await openPanel(tester);
      await key(tester, .enter);
      expect(kit.applied(.addField).single.last, isTrue);
      expectOne(kit.inTable(find.text('Text')));
    },
  );

  testWidgets(
    'a field or a row removed before its read leaves + and + New working',
    (tester) async {
      await kit.show(tester, [TablePart(expenses)]);
      final table = kit.views.single.block;
      final reads = holdDatabaseReads();
      Future<void> add() async {
        await openPanel(tester);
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

  testWidgets('a Block of a kind this Liquid cannot read names that kind', (
    tester,
  ) async {
    await kit.show(tester, [
      const TextPart('Above'),
      const UnknownPart('video'),
    ]);
    expectOne(find.text('This “video” Block needs a newer version of Liquid.'));
  });
}
