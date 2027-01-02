import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/app_locale.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/workspace/cell_values.dart';
import 'package:liquid/src/workspace/table_data.dart' as data show cellOf;
import 'package:liquid/src/workspace/table_tabs.dart';

import 'core_kit.dart';
import 'focus_kit.dart';
import 'mac_input.dart';

void main() {
  final kit = CoreKit(statusBar: true);

  Finder cellOf(String row, String field) =>
      kit.inTable(find.byKey(ValueKey('cell ${kit.id(row)} ${kit.id(field)}')));

  Finder editor() =>
      kit.inTable(inside(keyed('cell editor'), find.byType(TextField)));

  List<(String, String, BridgeCell)> written() => [
    for (final set in kit.applied(.setCell))
      (kit.nameOf(set.row)!, kit.nameOf(set.field)!, set.cell!),
  ];

  testWidgets('percent editing uses the same unit with or without a sign', (
    tester,
  ) async {
    await kit.show(tester, [TablePart(expenses)]);
    kit.change(
      mutation(
        .setFieldFormat,
        block: kit.blockAt(0),
        field: kit.id('amount'),
        format: const BridgeNumberFormat(
          style: .percent,
          currency: '',
          thousands: false,
        ),
      ),
    );
    await tester.pumpAndSettle();
    for (final (typed, shown) in [('12', '12%'), ('13%', '13%')]) {
      await tap(tester, cellOf('r1', 'amount'));
      await key(tester, .enter);
      await tester.enterText(editor(), typed);
      await key(tester, .enter);
      await tap(tester, cellOf('r1', 'amount'));
      await key(tester, .enter);
      expect(tester.widget<TextField>(editor()).controller!.text, shown);
      await key(tester, .enter);
    }
    expect(written().map((entry) => entry.$3.number), [0.12, 0.13]);
  });

  testWidgets('a decimal comma never multiplies a cell', (tester) async {
    await kit.show(tester, [TablePart(expenses)]);
    await tap(tester, cellOf('r1', 'amount'));
    await key(tester, .enter);
    await tester.enterText(editor(), '1,23,4');
    await key(tester, .enter);
    expect(written(), isEmpty);
    await tester.enterText(editor(), '400,5');
    await key(tester, .enter);
    expect(written().single.$3.number, 400.5);
  });

  Future<void> startNew(WidgetTester tester, {bool withDate = false}) async {
    await kit.show(tester, [
      TablePart(
        [],
        fields: [
          expenseFields.first,
          if (withDate) expenseFields[1],
          expenseFields[3],
        ],
      ),
    ]);
    await tabTo(tester, keyed('table grid'));
  }

  Future<void> releaseWrite(WidgetTester tester) async {
    final gate = kit.core.gate!;
    kit.core.gate = null;
    gate.complete();
    await tester.pumpAndSettle();
  }

  List<(String?, double?)> entries() => [
    for (final row in kit.core.rowsOf(kit.blockAt(0)))
      (
        data.cellOf(row, kit.id('name'))?.text,
        data.cellOf(row, kit.id('amount'))?.number,
      ),
  ];

  testWidgets('a second New cell keeps the revision from its first key', (
    tester,
  ) async {
    await startNew(tester);
    kit.core.gate = Completer();
    await pressKeys(tester, [.keyA, .tab, .digit4]);
    await releaseWrite(tester);
    final table = kit.blockAt(0);
    kit.change(
      mutation(
        .setCell,
        block: table,
        row: kit.core.rowsOf(table).single.id,
        field: kit.id('amount'),
        cell: cell(.number, number: 77),
      ),
    );
    await tester.pumpAndSettle();
    await key(tester, .enter);
    expect(entries(), [('a', 77.0)]);
    expect(await kit.workspace.mayClose(() {}), isFalse);
  });

  for (final follow in [false, true]) {
    testWidgets(
      'New keeps its destination when a field returns, follow=$follow',
      (tester) async {
        await startNew(tester);
        if (follow) kit.core.gate = Completer();
        await pressKeys(tester, [
          if (follow) ...[.keyA, .tab] else .arrowRight,
          .digit4,
        ]);
        if (follow) await releaseWrite(tester);
        kit.change(
          mutation(
            .removeField,
            block: kit.blockAt(0),
            field: kit.id('amount'),
          ),
        );
        await tester.pumpAndSettle();
        expectNone(editor());
        kit.core.now((b) => b.undo());
        await tester.pumpAndSettle();
        await pressKeys(tester, [.arrowRight, if (follow) .arrowDown, .f2]);
        expect(tester.widget<TextField>(editor()).controller!.text, '4');
        await key(tester, .enter);
        expect(entries(), [(follow ? 'a' : null, 4.0)]);
        expect(await kit.workspace.mayClose(() {}), isTrue);
      },
    );
  }

  for (final (typed, expected) in [('1.234,50', 1234.5), ('12,5%', 0.125)]) {
    testWidgets('New reads $typed in a German region', (tester) async {
      final prior = systemFormats;
      addTearDown(() => systemFormats = prior);
      systemFormats = {'LC_NUMERIC': 'de_DE'};
      await startNew(tester);
      await pressKeys(tester, [.arrowRight, .enter]);
      await tester.enterText(editor(), typed);
      await key(tester, .enter);
      expect(entries().single.$2, expected);
    });
  }

  for (final move in ['Tab', 'Shift+Tab', 'arrows']) {
    testWidgets('$move stays with the row being added', (tester) async {
      await startNew(tester, withDate: true);
      kit.core.gate = Completer();
      await pressKeys(tester, [.keyA, .tab]);
      if (move == 'Shift+Tab') {
        await chord(tester, .shiftLeft, .tab);
        await pressKeys(tester, [.keyB, .enter]);
      } else {
        if (move == 'Tab') {
          await key(tester, .tab);
        } else {
          await pressKeys(tester, [.arrowLeft, .arrowRight, .arrowRight]);
        }
        await pressKeys(tester, [.digit4, .enter]);
      }
      await releaseWrite(tester);
      expect(entries(), [move == 'Shift+Tab' ? ('b', null) : ('a', 4.0)]);
    });
  }

  testWidgets('Shift+Tab at the left edge leaves New ready for another row', (
    tester,
  ) async {
    await startNew(tester);
    kit.core.gate = Completer();
    await key(tester, .keyA);
    await chord(tester, .shiftLeft, .tab);
    await pressKeys(tester, [.keyB, .enter]);
    await releaseWrite(tester);
    expect(entries(), [('a', null), ('b', null)]);
  });

  testWidgets('an older close warning cannot discard a later refusal', (
    tester,
  ) async {
    await startNew(tester);
    await pressKeys(tester, [.arrowRight, .enter]);
    await tester.enterText(editor(), 'twelve');
    await key(tester, .enter);
    var left = false;
    expect(await kit.workspace.mayClose(() => left = true), isFalse);
    await tester.pumpAndSettle();
    expectOne(keyed('status open'));
    await key(tester, .keyT);
    await tester.enterText(editor(), 'thirteen');
    await key(tester, .enter);
    expectOne(keyed('status open'));
    await tap(tester, keyed('status open'));
    expect(left, isFalse);
    expectOne(keyed('status open'));
    expect(await kit.workspace.mayClose(() {}), isFalse);
    await key(tester, .f2);
    expect(tester.widget<TextField>(editor()).controller!.text, 'thirteen');
    await key(tester, .escape);
    expect(await kit.workspace.mayClose(() {}), isTrue);
  });

  testWidgets('a failed first add and its amount can be recovered together', (
    tester,
  ) async {
    await startNew(tester);
    kit.core.gate = Completer();
    kit.core.refuseNext = 1;
    await pressKeys(tester, [.keyA, .tab, .digit4, .enter]);
    await releaseWrite(tester);
    expect(entries(), isEmpty);
    expect(await kit.workspace.mayClose(() {}), isFalse);
    await pressKeys(tester, [.arrowLeft, .f2]);
    expect(tester.widget<TextField>(editor()).controller!.text, 'a');
    await pressKeys(tester, [.enter, .arrowRight, .f2]);
    expect(tester.widget<TextField>(editor()).controller!.text, '4');
    await key(tester, .enter);
    final canClose = await kit.workspace.mayClose(() {});
    expect(entries(), [('a', 4.0)]);
    expect(canClose, isTrue);
  });

  testWidgets('quitting with a locally invalid New amount', (tester) async {
    await startNew(tester);
    await pressKeys(tester, [.arrowRight, .enter]);
    await tester.enterText(editor(), 'twelve');
    expect(await kit.workspace.mayClose(() {}), isFalse);
  });

  testWidgets('a second entry does not discard an earlier refusal', (
    tester,
  ) async {
    await startNew(tester);
    kit.core.refuseNext = 1;
    await pressKeys(tester, [.keyA, .enter]);
    expect(kit.core.rowsOf(kit.blockAt(0)), isEmpty);
    expect(await kit.workspace.mayClose(() {}), isFalse);
    await pressKeys(tester, [.keyB, .enter]);
    expect(kit.core.rowsOf(kit.blockAt(0)).single.cells.single.value.text, 'b');
    await key(tester, .f2);
    expect(tester.widget<TextField>(editor()).controller!.text, 'a');
  });

  testWidgets('Tab finishes successive rows while the first save waits', (
    tester,
  ) async {
    const note = BridgeField(
      id: 'note',
      name: 'Note',
      kind: .text,
      options: [],
      formula: '',
    );
    await kit.show(tester, [
      TablePart([], fields: [expenseFields.first, expenseFields[3], note]),
    ]);
    await tabTo(tester, keyed('table grid'));
    kit.core.gate = Completer();
    const names = ['a', 'b', 'c'];
    const gap = Duration(milliseconds: 25);
    for (final name in names) {
      for (final text in [name, '4', name * 30]) {
        await tester.sendKeyEvent(.keyA, character: text[0]);
        await tester.pump(gap);
        for (var i = 2; i <= text.length; i++) {
          tester.testTextInput.enterText(text.substring(0, i));
          await (i.isEven ? tester.pump(gap) : tester.binding.delayed(gap));
        }
        await tester.sendKeyEvent(.tab);
        await tester.binding.delayed(gap);
      }
    }
    await releaseWrite(tester);
    expect(entries(), [for (final name in names) (name, 4.0)]);
    expect(
      kit.core
          .rowsOf(kit.blockAt(0))
          .map((row) => data.cellOf(row, kit.id('note'))?.text),
      names.map((name) => name * 30),
    );
    expect(await kit.workspace.mayClose(() {}), isTrue);
  }, variant: TargetPlatformVariant.only(.linux));

  testWidgets('a refused New amount stays visible after moving away', (
    tester,
  ) async {
    await startNew(tester);
    await pressKeys(tester, [.arrowRight, .keyQ, .enter, .arrowLeft]);
    expect(await kit.workspace.mayClose(() {}), isFalse);
    expectOne(kit.inTable(find.text('q')));
    await pressKeys(tester, [.arrowRight, .f2]);
    expect(tester.widget<TextField>(editor()).controller!.text, 'q');
    await tester.enterText(editor(), '4');
    await key(tester, .enter);
    expect(entries(), [(null, 4.0)]);
    expect(await kit.workspace.mayClose(() {}), isTrue);
  });

  testWidgets('a slow Tab saves the amount alongside its name', (tester) async {
    await startNew(tester);
    final gate = kit.core.gate = Completer();
    await pressKeys(tester, [.keyA, .tab, .digit4, .enter]);
    kit.core.gate = null;
    gate.complete();
    await tester.pumpAndSettle();
    final rows = kit.core.rowsOf(kit.blockAt(0));
    expect(rows, hasLength(1));
    expect(rows.single.cells.map((c) => c.value.number), contains(4));
  });

  testWidgets('input method commits before a frame preserve both fragments', (
    tester,
  ) async {
    await startNew(tester);
    for (final word in ['日', '本']) {
      tester.testTextInput.updateEditingValue(
        TextEditingValue(
          text: word,
          composing: const TextRange(start: 0, end: 1),
          selection: const TextSelection.collapsed(offset: 1),
        ),
      );
      tester.testTextInput.enterText(word);
    }
    await tester.pumpAndSettle();
    await key(tester, .enter);
    expect(
      kit.core.rowsOf(kit.blockAt(0)).single.cells.single.value.text,
      '日本',
    );
  }, variant: TargetPlatformVariant.only(.linux));

  testWidgets(
    'changing a View externally while editing New preserves the draft',
    (tester) async {
      await startNew(tester);
      await key(tester, .keyA);
      kit.retab((tab) => copiedTab(tab, layout: .list));
      await tester.pumpAndSettle();
      final canLeave = await kit.workspace.mayClose(() {});
      final stored = kit.core.rowsOf(kit.blockAt(0));
      expect(
        stored.any((r) => r.cells.any((c) => c.value.text == 'a')) || !canLeave,
        isTrue,
      );
    },
  );

  testWidgets('a delayed rejection after navigating away stays recoverable', (
    tester,
  ) async {
    await startNew(tester);
    final table = kit.blockAt(0);
    final gate = kit.core.gate = Completer();
    await pressKeys(tester, [.keyA, .enter]);
    kit.workspace.open.value = null;
    await tester.pumpAndSettle();
    kit.core.refuseNext = 1;
    kit.core.gate = null;
    gate.complete();
    await tester.pumpAndSettle();
    kit.workspace.openTable(table);
    await tester.pumpAndSettle();
    expect(kit.core.rowsOf(table), isEmpty);
    expect(await kit.workspace.mayClose(() {}), isFalse);
  });

  testWidgets('typed appointment retains its time and zone on New', (
    tester,
  ) async {
    await kit.show(tester, const [TablePart([])]);
    await tabTo(tester, keyed('table grid'));
    await pressKeys(tester, [.arrowRight, .enter]);
    const when = '2026-11-15 09:00 [Europe/Vienna]';
    await tester.enterText(editor(), when);
    await key(tester, .enter);
    final saved = kit.core
        .rowsOf(kit.blockAt(0))
        .single
        .cells
        .single
        .value
        .text;
    expect(saved, dateInput(when, 'en_US'));
  });

  testWidgets('a New draft can be discarded or refused and retried', (
    tester,
  ) async {
    await kit.show(tester, const [TablePart([])]);
    await tabTo(tester, keyed('table grid'));
    await key(tester, .f2);
    expectOne(editor());
    await pressKeys(tester, [.escape, .enter]);
    expectOne(editor());
    await key(tester, .escape);
    expect(kit.core.rowsOf(kit.blockAt(0)), isEmpty);
    kit.core.refuseNext = 1;
    await pressKeys(tester, [.keyA, .enter]);
    expectOne(kit.inTable(find.text('refused')));
    expectOne(kit.inTable(find.text('a')));
    await key(tester, .enter);
    expect(tester.widget<TextField>(editor()).controller!.text, 'a');
    await key(tester, .enter);
    expect(kit.core.rowsOf(kit.blockAt(0)).single.cells.first.value.text, 'a');
  });

  testWidgets('New accepts an existing Select value in its column', (
    tester,
  ) async {
    await kit.show(tester, [
      TablePart([], fields: [expenseFields.first, expenseFields[2]]),
    ]);
    await tabTo(tester, keyed('table grid'));
    await pressKeys(tester, [.arrowRight, .enter]);
    await tester.enterText(editor(), 'Home');
    await key(tester, .enter);
    expect(
      kit.core.rowsOf(kit.blockAt(0)).single.cells.single.value.text,
      kit.id('home'),
    );
  });

  testWidgets('Tab advances in the saved row', (tester) async {
    await kit.show(tester, [
      TablePart([], fields: [expenseFields.first, expenseFields[3]]),
    ]);
    await tabTo(tester, keyed('table grid'));
    await pressKeys(tester, [.keyA, .tab, .digit4, .enter]);
    expect(
      kit.core.rowsOf(kit.blockAt(0)).single.cells.map((c) => c.value.number),
      contains(4),
    );
  });

  testWidgets('insertion stays visible in a long Table', (tester) async {
    await kit.show(tester, [
      TablePart([
        for (var i = 0; i < 50; i++)
          rowWith('r$i', {'name': cell(.text, text: 'Row $i')}),
      ]),
    ]);
    await tap(tester, cellOf('r1', 'name'));
    await chord(tester, .shiftLeft, .enter);
    final inserted = kit.core.rowsOf(kit.blockAt(0))[2];
    expectOne(
      kit
          .inTable(
            find.byKey(ValueKey('cell ${inserted.id} ${kit.id('name')}')),
          )
          .hitTestable(),
    );
    await pressKeys(tester, [.keyX, .enter]);
    expect(kit.core.rowsOf(kit.blockAt(0))[2].cells.single.value.text, 'x');
  });

  void append(WidgetTester tester, String text) {
    final current = tester.widget<TextField>(editor()).controller!.text;
    tester.testTextInput.enterText(current + text);
  }

  testWidgets('New saves a matching name during search', (tester) async {
    await kit.show(tester, [TablePart(expenses)]);
    await tap(tester, keyed('table search'));
    await tester.enterText(keyed('table search field'), 'gro');
    await tester.pump(const Duration(milliseconds: 200));
    await tester.pumpAndSettle();
    await tap(tester, cellOf('r1', 'name'));
    await key(tester, .arrowDown);
    final gate = kit.core.gate = Completer();
    await key(tester, .keyG);
    append(tester, 'row');
    await key(tester, .enter);
    kit.core.gate = null;
    gate.complete();
    await tester.pumpAndSettle();
    expect(
      kit.core.rowsOf(kit.blockAt(0)).last.cells.firstOrNull?.value.text,
      'grow',
    );
  });

  testWidgets('Backspace corrects a New draft', (tester) async {
    await kit.show(tester, const [TablePart([])]);
    await tabTo(tester, keyed('table grid'));
    final gate = kit.core.gate = Completer();
    await key(tester, .keyA);
    append(tester, 'b');
    await key(tester, .backspace);
    append(tester, 'c');
    await key(tester, .enter);
    kit.core.gate = null;
    gate.complete();
    await tester.pumpAndSettle();
    expect(kit.core.rowsOf(kit.blockAt(0)).single.cells.first.value.text, 'ac');
  });

  testWidgets('two input method commits make one row', (tester) async {
    await kit.show(tester, const [TablePart([])]);
    await tabTo(tester, keyed('table grid'));
    final gate = kit.core.gate = Completer();
    for (final word in ['日', '日本']) {
      tester.testTextInput.updateEditingValue(
        TextEditingValue(
          text: word,
          composing: TextRange(start: word.length - 1, end: word.length),
          selection: TextSelection.collapsed(offset: word.length),
        ),
      );
      tester.testTextInput.enterText(word);
      await tester.pumpAndSettle();
    }
    kit.core.gate = null;
    gate.complete();
    await tester.pumpAndSettle();
    await key(tester, .enter);
    final rows = kit.core.rowsOf(kit.blockAt(0));
    expect(rows.map((r) => r.cells.firstOrNull?.value.text), ['日本']);
  }, variant: TargetPlatformVariant.only(.linux));

  testWidgets('a click after Enter keeps the submitted New value', (
    tester,
  ) async {
    await kit.show(tester, [TablePart(expenses)]);
    await tap(tester, cellOf('r2', 'name'));
    await key(tester, .arrowDown);
    final gate = kit.core.gate = Completer();
    await key(tester, .keyA);
    append(tester, 'b');
    await key(tester, .enter);
    await tap(tester, cellOf('r1', 'name'));
    kit.core.gate = null;
    gate.complete();
    await tester.pumpAndSettle();
    await pressKeys(tester, [.keyX, .enter]);
    expect(
      kit.core
          .rowsOf(kit.blockAt(0))
          .map(
            (r) => r.cells
                .where((c) => c.field == kit.id('name'))
                .firstOrNull
                ?.value
                .text,
          ),
      ['x', 'Electricity', 'ab'],
    );
  });

  testWidgets('undo a typed New row', (tester) async {
    await kit.show(tester, const [TablePart([])]);
    await tabTo(tester, keyed('table grid'));
    await pressKeys(tester, [.keyA, .enter]);
    expect(kit.core.rowsOf(kit.blockAt(0)).single.cells.first.value.text, 'a');
    await kit.workspace.undo();
    await tester.pumpAndSettle();
    expect(kit.core.rowsOf(kit.blockAt(0)), isEmpty);
  });

  testWidgets('Enter continues down the column through New', (tester) async {
    await kit.show(tester, [TablePart(expenses)]);
    await tap(tester, kit.inTable(find.text('New')));
    await tester.enterText(editor(), 'Flour');
    await key(tester, .enter);
    for (final letter in [LogicalKeyboardKey.keyS, LogicalKeyboardKey.keyM]) {
      await pressKeys(tester, [letter, .enter]);
    }
    expect(
      kit.core
          .rowsOf(kit.blockAt(0))
          .skip(2)
          .map((row) => row.cells.first.value.text),
      ['Flour', 's', 'm'],
    );
  });
  testWidgets('Shift+Enter immediately leaves the old row', (tester) async {
    await kit.show(tester, [TablePart(expenses)]);
    await tap(tester, cellOf('r1', 'name'));
    final gate = kit.core.gate = Completer();
    await chord(tester, .shiftLeft, .enter);
    await pressKeys(tester, [.keyX, .enter]);
    kit.core.gate = null;
    gate.complete();
    await tester.pumpAndSettle();
    final rows = kit.core.rowsOf(kit.blockAt(0));
    expect(
      rows.first.cells
          .firstWhere((cell) => cell.field == kit.id('name'))
          .value
          .text,
      'Groceries',
    );
    expect(rows[1].cells, isEmpty);
  });

  testWidgets(
    'New saves consecutive entries in order while the first write waits',
    (tester) async {
      await kit.show(tester, const [TablePart([])]);
      await tabTo(tester, keyed('table grid'));
      final gate = kit.core.gate = Completer();
      await tester.sendKeyEvent(.keyA);
      await tester.sendKeyEvent(.keyB);
      await tester.sendKeyEvent(.enter);
      await pressKeys(tester, [.keyC, .enter]);
      kit.core.gate = null;
      gate.complete();
      await tester.pumpAndSettle();
      expect(
        kit.core.rowsOf(kit.blockAt(0)).map((r) => r.cells.single.value.text),
        ['ab', 'c'],
      );
    },
  );

  testWidgets('Shift+F10 opens the selected cell menu', (tester) async {
    await kit.show(tester, [TablePart(expenses)]);
    await tap(tester, cellOf('r1', 'name'));
    await tester.sendKeyDownEvent(.shiftLeft);
    await key(tester, .f10);
    await tester.sendKeyUpEvent(.shiftLeft);
    await tester.pumpAndSettle();
    expectOne(find.text('Clear'));
    await tap(tester, find.text('Clear'));
    expectNone(find.text('Groceries'));
    expectOne(find.text('Electricity'));
  });

  testWidgets('the arrows and ⇥ move the selection', (tester) async {
    await kit.show(tester, [TablePart(expenses)]);
    await tap(tester, cellOf('r1', 'name'));
    await pressKeys(tester, [.arrowRight, .delete, .arrowDown, .delete]);
    await tester.sendKeyDownEvent(.shift);
    await key(tester, .tab);
    await tester.sendKeyUpEvent(.shift);
    await key(tester, .delete);
    await tap(tester, cellOf('r1', 'amount'));
    await pressKeys(tester, [.arrowRight, .tab]);
    expect(written().map((write) => (write.$1, write.$2)), [
      ('r1', 'date'),
      ('r2', 'date'),
      ('r2', 'name'),
    ]);
    await key(tester, .enter);
    expectOne(inside(cellOf('r2', 'name'), editor()));
  });

  testWidgets('keys typed before the editor still count', (tester) async {
    await kit.show(tester, [TablePart(expenses)]);
    await tap(tester, cellOf('r1', 'name'));
    await tester.sendKeyEvent(.keyA);
    await tester.sendKeyEvent(.keyC);
    await tester.sendKeyEvent(.backspace);
    await key(tester, .keyB);
    expect(tester.widget<TextField>(editor()).controller!.text, 'ab');
  });

  testWidgets('a dead key opens a selected cell with its letter', (
    tester,
  ) async {
    await kit.show(tester, [TablePart(expenses)]);
    await tap(tester, cellOf('r1', 'name'));
    await key(tester, .enter);
    final system = MacInput(tester)..hear();
    expect(system.text, 'Groceries');
    await key(tester, .escape);
    system.hear();
    await system.compose('´');
    await tester.sendKeyEvent(.keyE);
    expectNone(editor());
    await system.type('é');
    await key(tester, .keyT);
    expect(tester.widget<TextField>(editor()).controller!.text, 'ét');
  }, variant: const TargetPlatformVariant({.linux, .macOS}));

  testWidgets('Leave applies only to the invalid amount shown at close', (
    tester,
  ) async {
    await kit.show(tester, [TablePart(expenses)]);
    await tap(tester, cellOf('r1', 'amount'));
    await key(tester, .enter);
    await tester.enterText(editor(), '4x');
    Future<bool>? retried;
    void leave() => retried = kit.workspace.mayClose(leave);
    expect(await kit.workspace.mayClose(leave), isFalse);
    await tester.pumpAndSettle();
    await tester.enterText(editor(), '5x');
    await tap(tester, keyed('status open'));
    expect(await retried, isFalse);
    await tap(tester, keyed('status open'));
    expect(await retried, isTrue);
  });

  testWidgets('probe an older Leave action protects a later invalid edit', (
    tester,
  ) async {
    await kit.show(tester, [TablePart(expenses)]);
    await tap(tester, cellOf('r2', 'name'));
    await key(tester, .enter);
    await tester.enterText(editor(), 'Power');
    kit.change(
      mutation(
        .removeField,
        block: kit.views.single.block,
        field: kit.id('name'),
      ),
    );
    await tester.pumpAndSettle();
    Future<bool>? retried;
    expect(
      await kit.workspace.mayClose(() {
        retried = kit.workspace.mayClose(() {});
      }),
      isFalse,
    );
    await tester.pumpAndSettle();
    await tap(tester, cellOf('r1', 'amount'));
    await key(tester, .enter);
    await tester.enterText(editor(), '4x');
    await tap(tester, keyed('status open'));
    expect(await retried, isNot(true));
  });

  testWidgets('a removed column leaves its draft unsent', (tester) async {
    await kit.show(tester, [TablePart(expenses)]);
    await tap(tester, cellOf('r2', 'name'));
    await key(tester, .enter);
    await tester.enterText(editor(), 'Power');
    kit.change(
      mutation(
        .removeField,
        block: kit.views.single.block,
        field: kit.id('name'),
      ),
    );
    await tester.pumpAndSettle();
    final draft = kit.workspace.pendingValues.drafts.single;
    expect(draft.text, 'Power');
    expect(draft.refusal, isNotEmpty);
    expect(await kit.workspace.mayClose(() {}), isFalse);
  });

  for (final amount in ['4x', '43']) {
    testWidgets('a removed Table keeps $amount unsent', (tester) async {
      await kit.show(tester, [TablePart(expenses)]);
      await tap(tester, cellOf('r1', 'amount'));
      await key(tester, .enter);
      await tester.enterText(editor(), amount);
      final view = kit.views.single;
      kit.change(mutation(.removeView, page: kit.page, view: view.id));
      kit.change(mutation(.deleteTable, block: view.block));
      await tester.pumpAndSettle();
      final draft = kit.workspace.pendingValues.drafts.single;
      expect(draft.text, amount);
      expect(draft.refusal, isNotEmpty);
    });
  }

  testWidgets('an edit of a removed row is still sent', (tester) async {
    await kit.show(tester, [TablePart(expenses)]);
    await tap(tester, cellOf('r2', 'name'));
    await key(tester, .enter);
    await tester.enterText(editor(), 'Power');
    final table = kit.views.single.block;
    kit.change(mutation(.removeRow, block: table, row: kit.id('r2')));
    await tester.pumpAndSettle();
    expect(written().map((write) => (write.$1, write.$3.text)), [
      ('r2', 'Power'),
    ]);
  });

  group('date picker', () {
    final picker = find.byKey(const Key('date picker'));
    Finder inPicker(Finder finder) => inside(picker, finder);
    String typed(WidgetTester tester) => tester
        .widget<TextField>(inPicker(find.byType(TextField)))
        .controller!
        .text;

    Future<void> type(WidgetTester tester, String text) async {
      await typeInto(tester, inPicker(find.byType(TextField)), text);
    }

    List<(String, String?)> written() => [
      for (final set in kit.applied(.setCell))
        (
          kit.nameOf(set.row)!,
          set.cell!.kind == .date ? kit.nameOf(set.cell!.text) : null,
        ),
    ];

    Future<void> open(WidgetTester tester, String row) async {
      await tap(tester, cellOf(row, 'date'));
      await key(tester, .enter);
    }

    testWidgets('a removed date field keeps the typed date', (tester) async {
      await kit.show(tester, [TablePart(expenses)]);
      await open(tester, 'r1');
      await type(tester, '2026-10-');
      kit.change(
        mutation(
          .removeField,
          block: kit.views.single.block,
          field: kit.id('date'),
        ),
      );
      await tester.pumpAndSettle();
      expect(kit.workspace.pendingValues.drafts.single.text, '2026-10-');
    });

    for (final sorted in [false, true]) {
      testWidgets(
        'an untouched date picker closes on a new value (sorted $sorted)',
        (tester) async {
          await kit.show(tester, [TablePart(expenseRows)]);
          if (sorted) {
            kit.retab(
              (tab) => copiedTab(
                tab,
                sorts: [BridgeSort(field: kit.id('date'), descending: false)],
              ),
            );
          }
          await tester.pumpAndSettle();
          await open(tester, 'r3');
          expectOne(find.byKey(const Key('date picker')));
          kit.change(
            mutation(
              .setCell,
              block: kit.views.single.block,
              row: kit.id('r3'),
              field: kit.id('date'),
              cell: textValue(.date, '2026-12-24'),
            ),
          );
          await tester.pumpAndSettle();
          expect(written(), isEmpty);
          expectNone(picker);
        },
      );
    }

    testWidgets('a valid date survives window resize', (tester) async {
      await kit.show(tester, [TablePart(expenses)]);
      await open(tester, 'r1');
      await type(tester, '2026-10-15');
      addTearDown(tester.view.resetPhysicalSize);
      tester.view.physicalSize = const Size(2200, 1600);
      await tester.pumpAndSettle();
      expect(written(), [('r1', '2026-10-15')]);
      expectNone(picker);
    });

    testWidgets('Ctrl+A selects the date without typing a letter', (
      tester,
    ) async {
      await kit.show(tester, [TablePart(expenses)]);
      await open(tester, 'r1');
      final before = typed(tester);
      await tester.sendKeyDownEvent(.controlLeft);
      await tester.sendKeyEvent(.keyA, character: 'a');
      await tester.sendKeyUpEvent(.controlLeft);
      await tester.pump();
      expect(typed(tester), before);
      expect(
        tester
            .widget<TextField>(inPicker(find.byType(TextField)))
            .controller!
            .selection
            .textInside(before),
        before,
      );
    }, variant: TargetPlatformVariant.only(.linux));

    testWidgets('only an explicit confirmation rewrites the same date', (
      tester,
    ) async {
      await kit.show(tester, [TablePart(expenses)]);
      await open(tester, 'r1');
      await tester.tapAt(const Offset(1300, 850));
      await tester.pumpAndSettle();
      expect(written(), isEmpty);
      await open(tester, 'r1');
      await key(tester, .enter);
      expect(written(), [('r1', '2026-11-01')]);
    });

    testWidgets('choosing the device zone replaces the previous zone', (
      tester,
    ) async {
      await kit.show(tester, [TablePart(expenses)]);
      final zone = deviceZone();
      final other = zone == 'Europe/Vienna'
          ? 'America/New_York'
          : 'Europe/Vienna';
      final local = '2026-11-01T09:00[$zone]';
      final edit = dateText(local, shownDays('en_US'), editing: true);
      expect(dateInput(edit, 'en_US', held: '2026-11-01T09:00[$other]'), local);
    });

    testWidgets('a typed time follows the day through a keyboard move', (
      tester,
    ) async {
      await kit.show(tester, [TablePart(expenses)]);
      await open(tester, 'r1');
      await type(tester, '2027-01-05 25:10');
      await key(tester, .enter);
      expect(written(), isEmpty);
      await type(tester, '2:30pm');
      await key(tester, .arrowDown);
      await key(tester, .enter);
      expect(
        kit.applied(.setCell).single.cell!.text,
        startsWith('2026-11-02T14:30['),
      );
    });

    testWidgets('typing and esc write nothing; Clear empties', (tester) async {
      await kit.show(tester, [TablePart(expenses)]);
      await open(tester, 'r1');
      await type(tester, '2026-10-15');
      await key(tester, .escape);
      expectNone(picker);
      expect(written(), isEmpty);

      await key(tester, .enter);
      await tap(tester, inPicker(find.text('Clear')));
      expectNone(picker);
      final set = kit.applied(.setCell).single;
      expect(
        (kit.nameOf(set.row), kit.nameOf(set.field), set.cell!.kind),
        ('r1', 'date', BridgeCellKind.empty),
      );

      await tap(tester, cellOf('r2', 'date'));
      await key(tester, .digit1);
      expectOne(picker);
      expect(typed(tester), '1');
    });

    testWidgets('a click outside writes a day, drops a non-day', (
      tester,
    ) async {
      await kit.show(tester, [TablePart(expenses)]);
      await open(tester, 'r1');
      await type(tester, '2026-10-15');
      await tester.tapAt(const Offset(1300, 850));
      await tester.pumpAndSettle();
      expectNone(picker);
      expect(written(), [('r1', '2026-10-15')]);
      await open(tester, 'r2');
      await type(tester, 'soon');
      await tester.tapAt(const Offset(1300, 850));
      await tester.pumpAndSettle();
      expectNone(picker);
      expectNone(kit.inTable(find.text('“soon” is not a date.')));
      expect(written(), [('r1', '2026-10-15')]);
    });
  });

  testWidgets('the arrows after Esc come back to the cell, never to a title', (
    tester,
  ) async {
    await kit.show(tester, [TablePart(expenses)]);
    await tap(tester, cellOf('r2', 'name'));
    await key(tester, .escape);
    await pressKeys(tester, [.arrowDown, .arrowDown, .arrowDown, .arrowUp]);
    await key(tester, .keyA);
    expectOne(inside(cellOf('r2', 'name'), editor()));
    expect(tester.widget<TextField>(editor()).controller!.text, 'a');
  });

  testWidgets('New opens the first cell of its row for typing', (tester) async {
    await kit.show(tester, [TablePart(expenses)]);
    await tap(tester, kit.inTable(find.text('New')));
    expect(tester.widget<TextField>(editor()).focusNode!.hasFocus, isTrue);
    await tester.enterText(editor(), 'Power');
    await key(tester, .enter);
    expect(written().single.$3.text, 'Power');
    expect(kit.core.rowsOf(kit.views.single.block).last.cells, isNotEmpty);
  });

  testWidgets('New keeps the value its filter gives', (tester) async {
    await kit.show(tester, [TablePart(expenses)]);
    kit.retab(
      (tab) => copiedTab(
        tab,
        filters: [
          BridgeFilter(
            field: kit.id('name'),
            matches: .contains,
            value: textValue(.text, 'Rent'),
          ),
        ],
      ),
    );
    await tester.pumpAndSettle();
    await tap(tester, kit.inTable(find.text('New')));
    await tester.tapAt(tester.getCenter(find.byKey(const Key('page-title'))));
    await tester.pumpAndSettle();
    final row = kit.core.rowsOf(kit.views.single.block).last;
    expect(row.cells.map((cell) => cell.value.text), contains('Rent'));
  });

  testWidgets('New leaves the caret where the person went meanwhile', (
    tester,
  ) async {
    await kit.show(tester, [TablePart(expenses)]);
    final gate = kit.core.gate = Completer();
    await tester.tap(kit.inTable(find.text('New')));
    await tester.pump();
    await tester.tap(find.byKey(const Key('page-title')));
    await tester.pump();
    kit.core.gate = null;
    gate.complete();
    await tester.pumpAndSettle();
    expect(FocusManager.instance.primaryFocus?.debugLabel, 'Page title');
  });

  testWidgets('the arrow after Esc finds the row again when rows above went', (
    tester,
  ) async {
    await kit.show(tester, [TablePart(expenseRows)]);
    await tap(tester, cellOf('r2', 'name'));
    await key(tester, .escape);
    kit.core.person({
      'RemoveRows': {
        'block': kit.views.single.block,
        'rows': [kit.id('r1')],
      },
    });
    await tester.pumpAndSettle();
    await key(tester, .arrowDown);
    await key(tester, .keyA);
    expectOne(inside(cellOf('r2', 'name'), editor()));
  });
}
