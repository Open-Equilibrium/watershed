import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:desktop_drop/desktop_drop.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/status_bar.dart';
import 'package:liquid/src/downloads_folder.dart';
import 'package:liquid/src/reveal_file.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/theme/theme.dart';
import 'package:liquid/src/workspace/region.dart';
import 'package:liquid/src/workspace/table_block.dart';
import 'package:liquid/src/workspace/table_import_dialog.dart';
import 'package:liquid/src/workspace/table_import_model.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'core_kit.dart';
import 'focus_kit.dart';

void main() {
  final kit = CoreKit(statusBar: true);
  final dialog = find.byKey(const Key('table import dialog'));
  final import = find.byKey(const Key('import tables'));
  final undoIt = find.byKey(const Key('status undo'));

  void picks(Map<String, String> files) {
    final paths = [
      for (final MapEntry(:key, :value) in files.entries)
        kit.core.file(key, utf8.encode(value)),
    ];
    SourcePlatform.pick = ({bool multiple = false}) async => paths;
  }

  Future<void> importHere(WidgetTester tester) async {
    await areaMenu(tester);
    await tap(tester, find.byKey(const Key('import files')));
  }

  Future<void> importRows(WidgetTester tester) async {
    await tap(tester, find.byKey(const Key('view actions')));
    await tap(tester, find.text('Import rows…'));
  }

  BridgeTable named(String name) =>
      kit.core.tables.firstWhere((table) => table.name == name);

  String table() => kit.core.tables.single.id;

  String shown(BridgeField field, BridgeCell cell) => switch (cell.kind) {
    .number => '${cell.number}',
    .checkbox => '${cell.checked}',
    .select =>
      field.options.where((it) => it.id == cell.text).firstOrNull?.name ?? '',
    _ when cell.links.isNotEmpty =>
      cell.links.map((row) => row.name).join(', '),
    _ => cell.text ?? '',
  };

  List<String> rowsOf(String table) {
    final fields = kit.core.database(table).fields;
    return [
      for (final row in kit.core.rowsOf(table))
        [
          for (final field in fields)
            for (final cell in row.cells)
              if (cell.field == field.id) shown(field, cell.value),
        ].join(' | '),
    ];
  }

  const people = 'Name,City\nMira,Graz\nJon,Linz\n';

  testWidgets(
    'a .csv file becomes a Table once the check is confirmed, and one '
    'Undo removes it',
    (tester) async {
      await kit.show(tester, const [TextPart('October')]);
      picks({'People.csv': people});
      await importHere(tester);
      expectOne(dialog);
      expect(kit.core.tables, isEmpty);
      expectOne(find.textContaining('Nothing is written yet.'));
      expectOne(find.text('Mira · Jon'));
      await tap(tester, import);
      expectNone(dialog);
      expect(rowsOf(named('People').id), ['Mira | Graz', 'Jon | Linz']);
      expectOne(find.text('Imported 2 rows into “People”'));
      await tap(tester, undoIt);
      expect(kit.core.tables, isEmpty);
      await tester.pump(noticeFade);
    },
  );

  testWidgets('files dropped together link their Tables', (tester) async {
    await kit.show(tester, const [TextPart('October')]);
    picks({
      'Customers.csv': 'Name,City\nNorth Ltd,Graz\nSouth Ltd,Linz\n',
      'Invoices.csv': 'No.,Customer\nINV-1,North Ltd\nINV-2,South Ltd\n',
    });
    await importHere(tester);
    expectOne(find.text('Columns of Customers'));
    await tap(tester, find.byKey(const Key('import sheet 1')));
    expectOne(find.text('Columns of Invoices'));
    expectOne(find.text('Link to Customers'));
    await tap(tester, import);
    expect(rowsOf(named('Invoices').id), [
      'INV-1 | North Ltd',
      'INV-2 | South Ltd',
    ]);
    expectOne(find.text('Imported 4 rows into “Customers” and “Invoices”'));
    await tester.pump(noticeFade);
  });

  testWidgets('a column gets another kind, another name or is left out', (
    tester,
  ) async {
    await kit.show(tester, const [TextPart('October')]);
    picks({'Codes.csv': 'Code,Note,Count\nA1,x,1\nB2,y,2\n'});
    await importHere(tester);
    await tap(tester, find.byKey(const Key('import kind 2')));
    await tap(tester, find.text('Text').last);
    await tap(tester, find.byKey(const Key('import kind 1')));
    await tap(tester, find.text('Leave out').last);
    await tester.enterText(find.byKey(const Key('import name 0')), 'Key');
    await tester.pump(const Duration(milliseconds: 400));
    await tester.pumpAndSettle();
    await tap(tester, import);
    final fields = kit.core.database(named('Codes').id).fields;
    expect(
      [for (final field in fields) (field.name, field.kind)],
      [('Key', BridgeFieldKind.text), ('Count', BridgeFieldKind.text)],
    );
    await tester.pump(noticeFade);
  });

  testWidgets('a column of addresses is found, and another becomes one', (
    tester,
  ) async {
    await kit.show(tester, const [TextPart('October')]);
    picks({
      'People.csv':
          'Name,Site,Mail,Call\n'
          'Mira,https://mira.at,mira@mira.at,+43 1 234\n'
          'Jon,www.jon.at,jon@jon.at,ask Mira\n',
    });
    await importHere(tester);
    expectOne(find.text('URL'));
    await tap(tester, find.byKey(const Key('import kind 2')));
    await tap(tester, find.text('Text').last);
    expectNone(find.text('Email'));
    await tap(tester, find.byKey(const Key('import kind 3')));
    await tap(tester, find.text('Phone').last);
    expectOne(find.text('Phone'));
    await tap(tester, import);
    final fields = kit.core.database(named('People').id).fields;
    expect(
      [for (final field in fields) (field.kind, field.address)],
      [
        (BridgeFieldKind.text, null),
        (BridgeFieldKind.text, BridgeAddressKind.url),
        (BridgeFieldKind.text, null),
        (BridgeFieldKind.text, BridgeAddressKind.phone),
      ],
    );
    await tester.pump(noticeFade);
  });

  testWidgets('rows imported into a Table update the ones of the same name and '
      'show what changes', (tester) async {
    await kit.show(tester, [
      TablePart(expenseRows, name: 'Expenses', fields: expenseFields),
    ]);
    final before = rowsOf(table());
    picks({'may.csv': 'Name,Amount\nRent,980\nElectricity,96\nCoffee,4.5\n'});
    await importRows(tester);
    expectOne(find.text('Name is the same'));
    expectOne(find.text('Import 2 rows'));
    await tap(tester, find.byKey(const Key('import changes')));
    expectOne(find.textContaining('removed: 950 → added: 980'));
    await tap(tester, import);
    expectOne(find.text('Imported “may.csv”: 1 row added, 1 changed'));
    final after = rowsOf(table());
    expect(after, hasLength(4));
    expect(after[2], contains('980.0'));
    expect(after[1], before[1]);
    expect(after[3], startsWith('Coffee'));
    await tap(tester, undoIt);
    expect(rowsOf(table()), before);
    await tester.pump(noticeFade);
  });

  testWidgets('a Table that changes while the check is open is checked again', (
    tester,
  ) async {
    await kit.show(tester, [
      TablePart(expenseRows, name: 'Expenses', fields: expenseFields),
    ]);
    picks({'may.csv': 'Name,Amount\nRent,980\nRow 9,5\n'});
    await importRows(tester);
    kit.addRows(table(), [namedRow(9)]);
    final held = rowsOf(table());
    await tester.pumpAndSettle();
    await tap(tester, import);
    expectOne(dialog);
    expectOne(find.textContaining('changed meanwhile'));
    expect(rowsOf(table()), held);
    await tap(tester, import);
    expectNone(dialog);
    expect(rowsOf(table()), hasLength(4));
    expect(rowsOf(table()).last, contains('5.0'));
    await tester.pump(noticeFade);
  });

  testWidgets('a canceled import adds nothing', (tester) async {
    await kit.show(tester, const [TextPart('October')]);
    picks({'People.csv': people});
    await importHere(tester);
    final hold = kit.core.holds['import_tables'] = Completer<void>();
    await tester.tap(import);
    await tester.pump();
    await tester.pump(const Duration(seconds: 2));
    await tester.tap(find.byKey(const Key('status cancel')));
    await tester.pump();
    hold.complete();
    await tester.pumpAndSettle();
    expect(kit.core.tables, isEmpty);
    expectOne(find.text('Import canceled. Nothing was added.'));
    await tester.pump(noticeFade);
  });

  testWidgets('a file that is too long says so and opens no check', (
    tester,
  ) async {
    await kit.show(tester, const [TextPart('October')]);
    picks({
      'log.csv': ['No.', for (var at = 0; at < 20001; at++) '$at'].join('\n'),
    });
    await importHere(tester);
    expectNone(dialog);
    expect(kit.core.tables, isEmpty);
    expectOne(
      find.text(
        '“log.csv” has 20,001 rows. Liquid imports up to 20,000 at once. '
        'Nothing was added.',
      ),
    );
    await tester.pump(noticeFade);
  });

  testWidgets('an Excel file is refused with the way to go', (tester) async {
    await kit.show(tester, const [TextPart('October')]);
    picks({'Budget.xlsx': 'PK'});
    await importHere(tester);
    expectNone(dialog);
    expectOne(
      find.text(
        'Liquid reads .csv. Save “Budget.xlsx” as .csv, then import again.',
      ),
    );
    await tester.pump(noticeFade);
  });

  testWidgets('a .csv file dropped on a Table adds its rows there', (
    tester,
  ) async {
    await kit.show(tester, [
      TablePart(expenseRows, name: 'Expenses', fields: expenseFields),
    ]);
    final path = kit.core.file(
      'more.csv',
      utf8.encode('Name,Amount\nCoffee,4.5\n'),
    );
    Future<void> native(String method, Object arguments) async {
      await tester.binding.defaultBinaryMessenger.handlePlatformMessage(
        'desktop_drop',
        const StandardMethodCodec().encodeMethodCall(
          MethodCall(method, arguments),
        ),
        (_) {},
      );
      await tester.pumpAndSettle();
    }

    final Offset(:dx, :dy) = tester.getCenter(find.byType(TableBlock));
    await native('entered', [dx, dy]);
    await native('updated', [dx, dy]);
    expectOne(find.text('Drop .csv files to add rows to “Expenses”'));
    await native('performOperation', [path]);
    expectOne(dialog);
    await tap(tester, import);
    expect(rowsOf(table()).last, startsWith('Coffee'));
    expect(kit.views, hasLength(1));
    await tester.pump(noticeFade);
  });

  testWidgets('a name typed just before Enter is the one that is imported', (
    tester,
  ) async {
    await kit.show(tester, const [TextPart('October')]);
    picks({'People.csv': people});
    await importHere(tester);
    final name = find.byKey(const Key('import name 0'));
    await tester.enterText(name, 'Customer');
    await tester.sendKeyEvent(.enter);
    await tester.pumpAndSettle();
    expectNone(dialog);
    final fields = kit.core.database(named('People').id).fields;
    expect([for (final field in fields) field.name], ['Customer', 'City']);
    await tester.pump(noticeFade);
  });

  testWidgets('the names follow the file until one is typed', (tester) async {
    await kit.show(tester, const [TextPart('October')]);
    picks({'People.csv': people});
    await importHere(tester);
    String shownAt(int at) => tester
        .widget<TextField>(find.byKey(Key('import name $at')))
        .controller!
        .text;
    List<String> both() => [shownAt(0), shownAt(1)];
    expect(both(), ['Name', 'City']);
    final header = find.text('First line holds the names');
    await tap(tester, header);
    expect(both(), ['Column 1', 'Column 2']);
    await tester.enterText(find.byKey(const Key('import name 1')), 'Town');
    await tester.pump(const Duration(milliseconds: 400));
    await tester.pumpAndSettle();
    await tap(tester, header);
    expect(both(), ['Name', 'Town']);
    await tap(tester, import);
    final fields = kit.core.database(named('People').id).fields;
    expect([for (final field in fields) field.name], ['Name', 'Town']);
    await tester.pump(noticeFade);
  });

  testWidgets('a field picked for one column leaves out the other', (
    tester,
  ) async {
    await tester.binding.setSurfaceSize(const Size(1200, 1000));
    addTearDown(() => tester.binding.setSurfaceSize(null));
    await kit.show(tester, [
      TablePart(expenseRows, name: 'Expenses', fields: expenseFields),
    ]);
    picks({'may.csv': 'Name,Amount,Net\nRent,980,800\n'});
    await importRows(tester);
    await tap(tester, find.byKey(const Key('import columns')));
    Future<void> pick(int column, String field) async {
      await tap(tester, find.byKey(Key('import field $column')));
      final row = find.byWidgetPredicate(
        (it) => it is Text && it.textSpan?.toPlainText() == field,
      );
      await tap(tester, row);
    }

    Finder told(int column, String text) => find.descendant(
      of: find.byKey(Key('import field $column')),
      matching: find.text(text),
    );
    await pick(2, 'Amount');
    expectOne(told(1, 'Leave out'));
    await pick(1, 'Amount');
    expectOne(told(2, 'Leave out'));
    await tap(tester, import);
    expect(rowsOf(table())[2], contains('980.0'));
    await tester.pump(noticeFade);
  });

  testWidgets('a column that reads two ways is shown without unfolding', (
    tester,
  ) async {
    await kit.show(tester, [
      TablePart(expenseRows, name: 'Expenses', fields: expenseFields),
    ]);
    picks({'may.csv': 'Name,Date\nRent,03/04/2026\n'});
    await importRows(tester);
    expectNone(find.byKey(const Key('import field 0')));
    expectOne(find.byKey(const Key('import field 1')));
    expectOne(find.textContaining(RegExp('^Read as .*[.]\$')));
    await tester.sendKeyEvent(.escape);
    await tester.pumpAndSettle();
  });

  testWidgets('files that change the same row say which one counts', (
    tester,
  ) async {
    await tester.binding.setSurfaceSize(const Size(1200, 1000));
    addTearDown(() => tester.binding.setSurfaceSize(null));
    await kit.show(tester, [
      TablePart(expenseRows, name: 'Expenses', fields: expenseFields),
    ]);
    picks({
      'may.csv': 'Name,Amount\nRent,980\nCoffee,4\n',
      'june.csv': 'Name,Amount\nRent,990\nCoffee,4\n',
    });
    await importRows(tester);
    expectOne(find.text('Import 2 rows'));
    await tap(tester, find.byKey(const Key('import sheet 1')));
    expectOne(
      find.text(
        '“Rent” has other values in an earlier file. The ones in this file '
        'count.',
      ),
    );
    await tap(tester, import);
    expect(rowsOf(table()), hasLength(4));
    expect(rowsOf(table())[2], contains('990.0'));
    await tester.pump(noticeFade);
  });

  testWidgets('a file that is refused closes only its own check', (
    tester,
  ) async {
    await kit.show(tester, const [TextPart('October')]);
    final context = tester.element(find.byType(StatusBar));
    final area = kit.core.areas.single.id;
    Future<void> start(String name, String text) => importTables(
      context,
      kit.workspace,
      paths: [kit.core.file(name, utf8.encode(text))],
      target: (area: area, parent: null, page: null),
    );
    final hold = kit.core.holds['check_import'] = Completer<void>();
    final long = ['No.', for (var at = 0; at < 20001; at++) '$at'].join('\n');
    unawaited(start('log.csv', long));
    await tester.pump();
    kit.core.holds.remove('check_import');
    unawaited(start('People.csv', people));
    await tester.pump();
    await tester.pump(const Duration(seconds: 1));
    hold.complete();
    await tester.pumpAndSettle();
    expectOne(dialog);
    expectOne(find.text('Import “People.csv”'));
    await tap(tester, import);
    expectNone(dialog);
    expect(rowsOf(named('People').id), hasLength(2));
    await tester.pump(noticeFade);
  });

  testWidgets('nothing drops under an open dialog', (tester) async {
    await kit.show(tester, [
      TablePart(expenseRows, name: 'Expenses', fields: expenseFields),
    ]);
    Iterable<bool> enabled() => tester
        .widgetList<DropTarget>(find.byType(DropTarget, skipOffstage: false))
        .map((it) => it.enable);
    expect(enabled(), contains(true));
    picks({'may.csv': 'Name,Amount\nRent,980\n'});
    await importRows(tester);
    expectOne(dialog);
    expect(enabled(), everyElement(false));
    await tester.sendKeyEvent(.escape);
    await tester.pumpAndSettle();
    expect(enabled(), contains(true));
  });

  testWidgets('a failed export leaves no file and names keep their slash', (
    tester,
  ) async {
    await kit.show(tester, [
      TablePart(expenseRows, name: 'Budget 2025/26', fields: expenseFields),
    ]);
    final move = moveToDownloads;
    addTearDown(() => moveToDownloads = move);
    final asked = <String>[];
    moveToDownloads = (file, name) async {
      asked.addAll([file, name]);
      throw 'No Downloads folder was found.';
    };
    await tap(tester, find.byKey(const Key('view actions')));
    await tap(tester, find.text('Export…'));
    await tap(tester, find.text('The whole Table'));
    await tester.tap(find.byKey(const Key('export table')));
    final told = find.textContaining('Liquid did not export');
    await answer(tester, 'The report', () => told.evaluate().isNotEmpty);
    await tester.pumpAndSettle();
    expect(asked.last, 'Budget 2025-26.csv');
    expect(File(asked.first).parent.existsSync(), isFalse);
    await tester.pump(noticeFade);
  });

  testWidgets('the check fits a phone', (tester) async {
    await kit.show(tester, const [TextPart('October')]);
    final model = TableImportModel(
      state: kit.workspace,
      paths: [kit.core.file('People.csv', utf8.encode(people))],
      region: regionIn(tester.element(find.byType(Overlay).first)),
      target: (area: kit.core.areas.single.id, parent: null, page: null),
    );
    addTearDown(model.dispose);
    await model.load();
    await tester.binding.setSurfaceSize(const Size(390, 800));
    await tester.pumpWidget(
      MaterialApp(
        theme: liquidTheme(.light),
        home: Scaffold(body: TableImportDialog(model: model)),
      ),
    );
    await tester.pumpAndSettle();
    expectOne(find.byKey(const Key('import kind 1')));
    expect(tester.getRect(import).right, lessThanOrEqualTo(390));
  });

  testWidgets(
    'Export… writes the View as it is shown, or the whole Table, into '
    'Downloads',
    (tester) async {
      await kit.show(tester, [
        TablePart(expenseRows, name: 'Expenses', fields: expenseFields),
      ]);
      final move = moveToDownloads;
      final run = SystemOpener.run;
      addTearDown(() {
        moveToDownloads = move;
        SystemOpener.run = run;
      });
      final saved = <String, String>{};
      moveToDownloads = (file, name) async {
        saved[name] = File(file).readAsStringSync();
        return '/Downloads/$name';
      };
      final opened = <String>[];
      SystemOpener.run = (program, arguments) async {
        opened.add(arguments.last);
        return ProcessResult(0, 0, '', '');
      };
      await tap(tester, find.byKey(const Key('view actions')));
      await tap(tester, find.text('Export…'));
      expectOne(find.text('3 rows, 5 fields, in this order'));
      await tap(tester, find.text('The whole Table'));
      await tester.tap(find.byKey(const Key('export table')));
      final told = find.text('Exported 3 rows to “Expenses.csv”');
      await answer(tester, 'The notice', () => told.evaluate().isNotEmpty);
      await tester.pumpAndSettle();
      expect(saved.keys, ['Expenses.csv']);
      expect(const LineSplitter().convert(saved.values.single), [
        contains('Name,Date,Category,Amount,Paid'),
        startsWith('Groceries,2026-11-01,Food,84.2,'),
        startsWith('Electricity,2026-10-30,Home,96,'),
        startsWith('Rent,2026-10-27,Home,950,'),
      ]);
      await tap(tester, find.byKey(const Key('status open')));
      expect(opened.single, contains('/Downloads'));
      await tester.pump(noticeFade);
    },
  );
}
