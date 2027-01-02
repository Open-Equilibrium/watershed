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
import 'package:liquid/src/rust/api/automation.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/rust/third_party/liquid_core.dart';
import 'package:liquid/src/workspace/table_block.dart';
import 'package:liquid/src/workspace/table_tabs.dart' show copiedTab;
import 'package:liquid/src/workspace/workspace_state.dart' show SourcePlatform;

import 'core_kit.dart';
import 'focus_kit.dart';

void main() {
  void changeZone(CoreKit kit) {
    final zone = deviceZone() == 'Asia/Tokyo' ? 'Europe/Vienna' : 'Asia/Tokyo';
    kit.change(
      mutation(
        .setCell,
        block: kit.blockAt(0),
        row: kit.id('r2'),
        field: kit.id('date'),
        cell: cell(.date, text: '2027-01-03T08:30[$zone]'),
      ),
    );
  }

  testWidgets('an export warns of a new time zone before saving', (
    tester,
  ) async {
    final kit = CoreKit(statusBar: true);
    await kit.show(tester, [TablePart(expenseRows)]);
    final move = moveToDownloads;
    addTearDown(() => moveToDownloads = move);
    String? saved;
    moveToDownloads = (file, name) async {
      saved = File(file).readAsStringSync();
      return '/Downloads/$name';
    };
    await tap(tester, keyed('view actions'));
    await tapText(tester, 'Export…');
    await tapTexts(tester, ['Shown rows', 'CSV (.csv)']);
    changeZone(kit);
    await tester.pumpAndSettle();
    await tap(tester, keyed('export table'));
    final warning = find.textContaining('another time zone');
    await answer(
      tester,
      'Export or new warning',
      () => saved != null || warning.evaluate().isNotEmpty,
    );
    expect(saved, isNull);
    expectOne(warning);
    await tester.tap(keyed('export table'));
    await answer(tester, 'Confirmed export', () => saved != null);
    expect(saved, contains('2027-01-03 08:30'));
    await tester.pumpAndSettle();
    await tester.pump(noticeFade);
  });

  final kit = CoreKit(statusBar: true);
  final message = find.byKey(const Key('import message'));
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

  void giveIds() => kit.core.person({
    'AddIdField': {
      'block': table(),
      'place': 'First',
      'name': 'ID',
      'prefix': 'EX',
    },
  });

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

  testWidgets('a .csv file becomes a Table at once, and one Undo removes it', (
    tester,
  ) async {
    await kit.show(tester, const [TextPart('October')]);
    picks({'People.csv': people});
    await importHere(tester);
    expectNone(find.byType(Dialog));
    expect(rowsOf(named('People').id), ['Mira | Graz', 'Jon | Linz']);
    expectOne(find.text('Imported 2 rows into “People”'));
    await tap(tester, undoIt);
    expect(kit.core.tables, isEmpty);
    await tester.pump(noticeFade);
  });

  testWidgets('files dropped together link their Tables', (tester) async {
    await kit.show(tester, const [TextPart('October')]);
    picks({
      'Customers.csv': 'Name,City\nNorth Ltd,Graz\nSouth Ltd,Linz\n',
      'Invoices.csv': 'No.,Customer\nINV-1,North Ltd\nINV-2,South Ltd\n',
    });
    await importHere(tester);
    expect(rowsOf(named('Invoices').id), [
      'INV-1 | North Ltd',
      'INV-2 | South Ltd',
    ]);
    expectOne(mentioning(['Imported 4 rows', 'Customers', 'Invoices']));
    await tester.pump(noticeFade);
  });

  testWidgets('names that are cut, stand twice or are read as a row are told', (
    tester,
  ) async {
    Finder told(String text) => inside(message, find.textContaining(text));
    await kit.show(tester, [
      TablePart(expenseRows, name: 'Expenses', fields: expenseFields),
    ]);
    picks({'a.csv': 'Name,Note,Note,${'x' * 201}\nCoffee,a,b,c\n'});
    await importRows(tester);
    expectOne(told('3 columns have no field of their name'));
    expectOne(told('“Note”, “Note 2”, “xxx'));
    expectOne(told('is only the start of a longer name'));
    await tap(tester, find.text('Done'));
    picks({'b.csv': 'Item,Note,Note\nCoffee,a,b\n'});
    await importHere(tester);
    expect(rowsOf(named('b').id), ['Item | Note | Note', 'Coffee | a | b']);
    expectOne(told('The first line was read as a row'));
    await tap(tester, find.text('Done'));
    await tester.pump(noticeFade);
  });

  testWidgets('rows go into a Table by equal names, and a message says what '
      'did not fit', (tester) async {
    await tester.binding.setSurfaceSize(const Size(390, 800));
    addTearDown(() => tester.binding.setSurfaceSize(null));
    await kit.show(tester, [
      TablePart(expenseRows, name: 'Expenses', fields: expenseFields),
    ]);
    final before = rowsOf(table());
    picks({
      'may.csv':
          'Name,Amount,Date,Note\n'
          'Rent,980,,\n'
          'Coffee,about 4,03/04/2026,at work\n',
    });
    await importRows(tester);
    expectOne(message);
    expectOne(find.text('Imported “may.csv”: 2 rows added'));
    for (final told in [
      '“Amount”: 1 of 2 is no number: “about 4”. It is in the field “Amount '
          '(text)”.',
      '“Date” reads two ways. It was read as month, day, year.',
      'No field is named “Note”, so it became a new field.',
      '1 row has the same first value as a row already in “Expenses”: “Rent”. '
          'It was added as a new row.',
    ]) {
      expectOne(find.text(told));
    }
    final after = rowsOf(table());
    expect(after, hasLength(5));
    for (final (at, row) in before.indexed) {
      expect(after[at], startsWith(row));
    }
    expect(after[3], allOf(startsWith('Rent'), contains('980.0')));
    expect(after[4], allOf(contains('about 4'), contains('at work')));
    await tap(tester, find.byKey(const Key('import undo')));
    expectNone(message);
    expect(rowsOf(table()), before);
    await tester.pump(noticeFade);
  });

  testWidgets('only a row that the file names by its ID changes, and what '
      'is typed when the message opens does not close it', (tester) async {
    await kit.show(tester, [
      TablePart(expenseRows, name: 'Expenses', fields: expenseFields),
    ]);
    giveIds();
    await tester.pumpAndSettle();
    final before = rowsOf(table());
    final asked = <String>[];
    kit.workspace.askLiquid = asked.add;
    picks({
      'may.csv':
          'ID,Name,Date,Amount\n'
          'EX-3,Rent,2026-10-28,980\n'
          ',Groceries,,5\n'
          ',Electricity,,6\n'
          ',Rent,,7\n',
    });
    final hold = kit.core.holds['import_tables'] = Completer<void>();
    await tap(tester, find.byKey(const Key('view actions')));
    await tester.tap(find.text('Import rows…'));
    await tester.pump(const Duration(seconds: 2));
    await tester.showKeyboard(find.byType(EditableText).last);
    kit.core.holds.remove('import_tables');
    await letArrive(tester, hold);
    expectTexts([
      'Imported “may.csv”: 3 rows added, 2 values changed in 1 row',
      '3 rows have the same first value as rows already in “Expenses”: '
          '“Groceries”, “Electricity” and more. They were added as new rows.',
    ]);
    final after = rowsOf(table());
    expect(after, hasLength(6));
    expect(after.take(2), before.take(2));
    expect(after[2], allOf(startsWith('EX-3 | Rent'), contains('980.0')));
    for (final typed in const <LogicalKeyboardKey>[.enter, .space]) {
      await tester.sendKeyEvent(typed);
      await tester.pumpAndSettle();
      expectOne(message);
    }
    await pressKeys(tester, [.tab, .enter]);
    expectNone(message);
    expect(asked, isEmpty);
    expect(rowsOf(table()), after);
    await tester.pump(noticeFade);
  });

  testWidgets('Undo in the message takes back this import and nothing else', (
    tester,
  ) async {
    await kit.show(tester, [
      TablePart(expenseRows, name: 'Expenses', fields: expenseFields),
    ]);
    giveIds();
    await tester.pumpAndSettle();
    final before = rowsOf(table());
    picks({'may.csv': 'ID,Name,Amount,Note\nEX-3,Changed,1,n\n,New,2,m\n'});
    final hold = kit.core.holds['import_tables'] = Completer<void>();
    await tap(tester, find.byKey(const Key('view actions')));
    await tester.tap(find.text('Import rows…'));
    await tester.pump(const Duration(seconds: 2));
    final renamed = kit.workspace.apply(
      mutation(.renamePage, page: kit.page, text: 'My own words'),
    );
    await tester.pump();
    kit.core.holds.remove('import_tables');
    await letArrive(tester, hold);
    await renamed;
    await tester.pumpAndSettle();
    await tap(tester, find.byKey(const Key('import undo')));
    expect(rowsOf(table()), before);
    expect(kit.core.pagesOf(kit.core.areas.first.id).map((it) => it.title), [
      'My own words',
    ]);
    await tester.pump(noticeFade);
  });

  for (final (what, since, taken, told) in [
    ('keeps a value changed since', 2, true, '1 value was changed since'),
    ('leaves an imported row someone worked on', 3, false, 'cleanly: '),
    ('says when nothing is left', null, true, 'nothing of it is left'),
  ]) {
    testWidgets('Undo in the message $what', (tester) async {
      await kit.show(tester, [
        TablePart(expenseRows, name: 'Expenses', fields: expenseFields),
      ]);
      giveIds();
      await tester.pumpAndSettle();
      final before = rowsOf(table());
      picks({'may.csv': 'ID,Name,Amount,Note\nEX-3,Changed,1,a\n,New,2,b\n'});
      await importRows(tester);
      final kept = taken ? before : rowsOf(table());
      if (since == null) {
        await kit.workspace.undo();
      } else {
        kit.core.person({
          'SetCell': {
            'block': table(),
            'row': kit.core.rowsOf(table())[since].id,
            'field': kit.id('name'),
            'value': {'Text': 'My own'},
          },
        });
        final name = taken ? 'Rent' : 'New';
        kept[since] = kept[since].replaceFirst(name, 'My own');
      }
      await tester.pumpAndSettle();
      await tap(tester, find.byKey(const Key('import undo')));
      expectOne(find.textContaining(told));
      expect(rowsOf(table()), kept);
      await tester.pump(noticeFade);
    });
  }

  testWidgets('every row, column and value that does not fit is told, with the '
      'way to an agent and back', (tester) async {
    BridgeField field(String name, FieldKind kind, {String? link}) =>
        BridgeField(
          id: name.toLowerCase(),
          name: name,
          kind: kind,
          options: const [],
          formula: '',
          link: link,
        );
    final parts = [
      TablePart(
        [
          for (final id in ['t1', 't2'])
            rowWith(id, {'person': cell(.text, text: 'Twin')}),
        ],
        name: 'Clients',
        hidden: 'clients',
        fields: [field('Person', .text)],
      ),
      TablePart(
        expenseRows,
        name: 'Expenses',
        fields: [
          ...expenseFields,
          field('Client', .link, link: 'clients'),
          field('Sum', .formula),
        ],
      ),
    ];
    final extra = [for (var at = 0; at < 40; at++) 'Extra $at'].join(',');
    const quiet =
        '“Thank” did not start. Rows from a file start no Automation.';
    final cases = <(String, List<String>)>[
      (
        'ID,Amount,Date,Category,Sum\nEX-1,#N/A,2026-12-01 08:30,Travel,5\n',
        [
          '“Amount”: 1 error value such as #N/A stayed out.',
          '“Date”: times in 1 row use ${deviceZone()}.',
          '“Category” has 1 new option: “Travel”.',
          '“Sum” stayed out with 1 value, because this field takes none from '
              'a file.',
        ],
      ),
      (
        'ID,Name,Client\n,Gift,Twin\n,Card,Zed\n',
        [
          '“Client”: “Twin”, “Zed” are in Clients more than once or not at '
              'all. New names were added there as rows, the others are in the '
              'field “Client (text)”.',
          quiet,
        ],
      ),
      (
        'ID,Amount\nEX-1,1\nEX-1,2\n',
        ['1 row stayed out, because a lower one has the same ID: “EX-1”.'],
      ),
      (
        'ID,Name\n17,Phone\n18,Internet\n19,Water\n',
        [
          '3 rows had an ID that is not in “Expenses” and got a new one: '
              '“17”, “18” and more.',
          quiet,
        ],
      ),
      (
        'ID,Amount,Amount\nEX-1,8,9\n',
        [
          'The field “Amount” already took another column of that name, so '
              'this one became a new field, “Amount 2”.',
        ],
      ),
      (
        'ID,$extra\nEX-1,$extra\n',
        [
          '40 columns have no field of their name, so they became new fields: '
              '“Extra 0”, “Extra 1”, “Extra 2” and more.',
        ],
      ),
      (
        'Name,Amount\n',
        [
          'The file has only one line. It was read as the names of the '
              'columns, so there was no row to add.',
        ],
      ),
      (
        'ID,Name,Amount\nEX-2,Power,4\nEX-1,"Groceries and mo',
        [
          'The file ends inside a quoted text. The quote opens in line 3 and '
              'never closes, so the end of the file may be missing.',
        ],
      ),
      ('ID,Amount\nEX-3,950\n', ['The row is already in “Expenses”.']),
    ];
    await kit.show(tester, parts);
    final expenses = named('Expenses').id;
    kit.core.person({
      'AddIdField': {
        'block': expenses,
        'place': 'First',
        'name': 'ID',
        'prefix': 'EX',
      },
    });
    kit.change(
      mutation(
        .createAutomation,
        automationSetup: BridgeAutomationSetup(
          name: 'Thank',
          trigger: BridgeTrigger(kind: .rowAdded, table: expenses),
          conditions: const [],
          steps: const [
            BridgeStep(kind: .notify, cells: [], message: 'Thanks'),
          ],
        ),
      ),
    );
    await tester.pumpAndSettle();
    kit.workspace.askLiquid = (_) {};
    final before = rowsOf(expenses);
    for (final (file, notes) in cases) {
      picks({'may.csv': file});
      await importRows(tester);
      final shown = [
        for (final text
            in find
                .descendant(of: message, matching: find.byType(Text))
                .evaluate())
          (text.widget as Text).data,
      ];
      expect(shown.skip(1).take(notes.length), notes);
      expect(
        find.byKey(const Key('import ask')),
        file == cases.last.$1 ? findsNothing : findsOneWidget,
      );
      final undo = find.byKey(const Key('import undo'));
      final written = undo.evaluate().isNotEmpty;
      await tap(tester, written ? undo : find.text('Done'));
      expect(rowsOf(expenses), before, reason: file);
      await tester.pump(noticeFade);
    }
  });

  testWidgets('a file without a name of the Table adds nothing and can go to '
      'an agent, who gets it only when the person sends', (tester) async {
    await kit.show(tester, [
      TablePart(expenseRows, name: 'Expenses', fields: expenseFields),
    ]);
    final before = rowsOf(table());
    final asked = <String>[];
    kit.workspace.askLiquid = asked.add;
    picks({'may.csv': 'Article,Total\nRent,980\n'});
    await importRows(tester);
    expect(rowsOf(table()), before);
    expectTexts([
      'Nothing was imported from “may.csv”',
      'No column of “may.csv” has the name of a field in “Expenses”.',
    ]);
    expectOne(find.textContaining('provider sees what is in it'));
    expectOne(find.textContaining('an agent on another one cannot open it'));
    expect(asked, isEmpty);
    await tap(tester, find.byKey(const Key('import ask')));
    expectNone(message);
    expect(asked.single, allOf(contains('/may.csv'), contains('“Expenses”')));
  });

  testWidgets('a canceled import adds nothing', (tester) async {
    await kit.show(tester, const [TextPart('October')]);
    picks({'People.csv': people});
    final hold = kit.core.holds['import_tables'] = Completer<void>();
    await importHere(tester);
    await tester.pump(const Duration(seconds: 2));
    await tapAndPump(tester, find.byKey(const Key('status cancel')));
    await letArrive(tester, hold);
    expect(kit.core.tables, isEmpty);
    expectOne(find.text('Import canceled. Nothing was added.'));
    await tester.pump(noticeFade);
  });

  testWidgets('a file that is too long says so and adds nothing', (
    tester,
  ) async {
    await kit.show(tester, const [TextPart('October')]);
    picks({
      'log.csv': ['No.', for (var at = 0; at < 20001; at++) '$at'].join('\n'),
    });
    await importHere(tester);
    expect(kit.core.tables, isEmpty);
    expectText(
      '“log.csv” has 20,001 rows. Liquid imports up to 20,000 at once. '
      'Nothing was added.',
    );
    await tester.pump(noticeFade);
  });

  testWidgets('an Excel file goes to an agent only when one is connected and '
      'the person asks', (tester) async {
    await kit.show(tester, const [TextPart('October')]);
    final asked = <String>[];
    kit.workspace.askLiquid = asked.add;
    picks({'Budget.xlsx': 'PK'});
    await importHere(tester);
    expectNone(find.byType(Dialog));
    expectOne(mentioning(['Budget.xlsx', '.csv']));
    await tester.pump(noticeFade);
    kit.workspace.agentAnswers = () => true;
    await importHere(tester);
    expectOne(find.textContaining('provider sees what is in it'));
    await tap(tester, find.text('Cancel'));
    expect(asked, isEmpty);
    await importHere(tester);
    await tap(tester, find.byKey(const Key('import ask')));
    expectNone(find.byType(Dialog));
    expect(asked.single, contains('/Budget.xlsx'));
    expect(asked.single, contains(kit.core.areas.first.id));
    expect(kit.core.tables, isEmpty);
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
    expectOne(mentioning(['.csv', 'add rows', 'Expenses']));
    await native('performOperation', [path]);
    expect(rowsOf(table()).last, startsWith('Coffee'));
    expect(kit.views, hasLength(1));
    await tester.pump(noticeFade);
  });

  testWidgets('files that change the same row say which one counts', (
    tester,
  ) async {
    await tester.binding.setSurfaceSize(const Size(1200, 1000));
    addTearDown(() => tester.binding.setSurfaceSize(null));
    await kit.show(tester, [
      TablePart(expenseRows, name: 'Expenses', fields: expenseFields),
    ]);
    giveIds();
    await tester.pumpAndSettle();
    picks({
      'may.csv': 'ID,Amount\nEX-3,980\n',
      'june.csv': 'ID,Amount\nEX-3,990\n',
    });
    await importRows(tester);
    expectText(
      'june.csv: “Rent” has other values in an earlier file. The ones in '
      'this file count.',
    );
    await tester.sendKeyEvent(.escape);
    await tester.pumpAndSettle();
    expect(rowsOf(table()), hasLength(3));
    expect(rowsOf(table())[2], contains('990.0'));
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
    await tap(tester, find.byKey(const Key('view actions')));
    await tap(tester, find.text('Export…'));
    expect(enabled(), everyElement(false));
    await tester.sendKeyEvent(.escape);
    await tester.pumpAndSettle();
    expect(enabled(), contains(true));
  });

  testWidgets(
    'canceled and failed exports leave no file and names are portable',
    (tester) async {
      await kit.show(tester, [
        TablePart(
          expenseRows,
          name: 'CON.Budget 2025/26?',
          fields: expenseFields,
        ),
      ]);
      final move = moveToDownloads;
      addTearDown(() => moveToDownloads = move);
      final asked = <String>[];
      moveToDownloads = (file, name) async {
        asked.addAll([file, name]);
        throw 'could not create /private/.partial';
      };
      await tap(tester, find.byKey(const Key('view actions')));
      await tapTexts(tester, ['Export…', 'Cancel']);
      expect(asked, isEmpty);
      await tap(tester, find.byKey(const Key('view actions')));
      await tapTexts(tester, ['Export…', 'The whole Table']);
      await tester.tap(find.byKey(const Key('export table')));
      final told = find.textContaining('Liquid did not export');
      await answer(tester, 'The report', () => told.evaluate().isNotEmpty);
      await tester.pumpAndSettle();
      expectNone(find.textContaining('.partial'));
      final pick = SourcePlatform.pickFolder;
      addTearDown(() => SourcePlatform.pickFolder = pick);
      final folder = File(kit.core.file('other')).parent;
      SourcePlatform.pickFolder = () async => folder.path;
      await tapText(tester, 'Choose folder…');
      final copy = File('${folder.path}/${asked.last}');
      await answer(
        tester,
        'Saved elsewhere',
        () => find.textContaining('Exported 3 rows').evaluate().isNotEmpty,
      );
      expect(copy.readAsBytesSync().take(2), [80, 75]);
      expect(asked.last, '_CON.Budget 2025-26-.xlsx');
      expect(File(asked.first).parent.existsSync(), isFalse);
      await tester.pump(noticeFade);
    },
  );

  testWidgets(
    'Export can be canceled during the check and reports later changes',
    (tester) async {
      await kit.show(tester, [TablePart(expenseRows)]);
      final move = moveToDownloads;
      addTearDown(() => moveToDownloads = move);
      final saved = <String>[];
      moveToDownloads = (file, name) async {
        saved.add(name);
        return '/Downloads/$name';
      };
      await tap(tester, keyed('view actions'));
      await tapText(tester, 'Export…');
      final checking = kit.core.holds['whole_table'] = Completer<void>();
      final reads = kit.core.called('whole_table').length;
      final previews = kit.core.called('export_cells').length;
      await tester.tap(keyed('export table'));
      await tester.tap(keyed('export table'));
      await tester.pumpAndSettle();
      expect(kit.core.called('whole_table'), hasLength(reads + 1));
      await tester.tap(find.text('Cancel'));
      kit.core.holds.remove('whole_table');
      checking.complete();
      await tester.pumpAndSettle();
      expectNone(keyed('table export dialog'));
      expect(kit.core.called('export_cells'), hasLength(previews));
      expect(saved, isEmpty);
      for (final remove in [false, true]) {
        await tap(tester, keyed('view actions'));
        await tapText(tester, 'Export…');
        final writing = kit.core.holds['export_cells:write'] =
            Completer<void>();
        await tap(tester, keyed('export table'));
        expectNone(keyed('table export dialog'));
        if (remove) {
          kit.change(mutation(.removeRow, block: table(), row: kit.id('r2')));
        } else {
          changeZone(kit);
        }
        writing.complete();
        await tester.pumpAndSettle();
        expectNone(keyed('table export dialog'));
        expectOne(
          find.text('The rows or fields changed. Check the export again.'),
        );
        expect(saved, isEmpty);
        await tester.pump(noticeFade);
      }
    },
  );

  for (final layout in [BridgeLayout.board, BridgeLayout.calendar]) {
    testWidgets('Export offers only the whole Table on $layout', (
      tester,
    ) async {
      await kit.show(tester, [TablePart(expenseRows)]);
      kit.retab(
        (tab) => copiedTab(
          tab,
          layout: layout,
          group: (kit.id('category'),),
          date: (kit.id('date'),),
          cards: (const <String>[],),
          hidden: [
            BridgeHiddenGroup(
              field: kit.id('category'),
              value: cell(.select, text: kit.id('food')),
            ),
          ],
        ),
      );
      kit.workspace.openTable(table());
      await tester.pumpAndSettle();
      expectNone(find.text('Groceries'));
      await tap(tester, keyed('table actions'));
      await tapText(tester, 'Export…');
      expectOne(find.text('The whole Table'));
      expectNone(find.text('Shown rows'));
    });
  }

  for (final list in [false, true]) {
    testWidgets(
      'Export confirms changed ${list ? 'List rows' : 'Table order'}',
      (tester) async {
        await kit.show(tester, [TablePart(expenseRows)]);
        final amount = kit.id('amount');
        kit.retab(
          (tab) => copiedTab(
            tab,
            layout: list ? .list : .table,
            cards: list ? ([amount],) : null,
            filters: [
              BridgeFilter(
                field: amount,
                matches: .above,
                value: cell(.number, number: 90),
              ),
            ],
          ),
        );
        kit.workspace.openTable(table());
        await tester.pumpAndSettle();
        final move = moveToDownloads;
        addTearDown(() => moveToDownloads = move);
        final saved = <String>[];
        moveToDownloads = (file, name) async {
          saved.addAll(File(file).readAsLinesSync());
          return '/Downloads/$name';
        };
        await tap(tester, keyed('table actions'));
        await tapText(tester, 'Export…');
        expect(
          tester
              .widget<RadioGroup<bool>>(find.byType(RadioGroup<bool>))
              .groupValue,
          isTrue,
        );
        await tapTexts(tester, ['Shown rows', 'CSV (.csv)']);
        expectOne(find.text('2 rows, ${list ? 2 : 5} fields, in this order'));
        kit.retab(
          (tab) => list
              ? copiedTab(tab, filters: const [])
              : copiedTab(
                  tab,
                  sorts: [BridgeSort(field: amount, descending: true)],
                ),
        );
        await tester.pumpAndSettle();
        await tap(tester, keyed('export table'));
        expect(saved, isEmpty);
        expectOne(
          find.text('The rows or fields changed. Check the export again.'),
        );
        expectOne(
          find.text(
            list
                ? '3 rows, 2 fields, in this order'
                : '2 rows, 5 fields, in this order',
          ),
        );
        await tester.tap(keyed('export table'));
        await answer(tester, 'The export', () => saved.isNotEmpty);
        expect(
          saved,
          list
              ? [
                  endsWith('Name,Amount'),
                  'Groceries,84.2',
                  'Electricity,96',
                  'Rent,950',
                ]
              : [
                  contains('Name,Date'),
                  startsWith('Rent,'),
                  startsWith('Electricity,'),
                ],
        );
        await tester.pumpAndSettle();
        await tester.pump(noticeFade);
      },
    );
  }

  testWidgets('grouped CSV export survives a cell edit while collecting rows', (
    tester,
  ) async {
    await kit.show(tester, [TablePart(expenseRows)]);
    kit.retab((tab) => copiedTab(tab, group: (kit.id('category'),)));
    await tester.pumpAndSettle();
    await tap(tester, find.byKey(const Key('view actions')));
    final reading = kit.core.holds['row_ids'] = Completer<void>();
    await tester.tap(find.text('Export…'));
    await answer(
      tester,
      'The grouped rows',
      () => kit.core.called('row_ids').isNotEmpty,
    );
    kit.change(
      mutation(
        .setCell,
        block: kit.blockAt(0),
        row: kit.id('r2'),
        field: kit.id('paid'),
        cell: cell(.checkbox, checked: true),
      ),
    );
    kit.core.holds.remove('row_ids');
    reading.complete();
    await tester.pumpAndSettle();
    final rows = find.text('3 rows, 5 fields, in this order');
    await answer(
      tester,
      'The View export',
      () =>
          rows.evaluate().isNotEmpty ||
          find.textContaining('did not export').evaluate().isNotEmpty,
    );
    expectOne(rows);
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
      await tapTexts(tester, ['The whole Table', 'CSV (.csv)']);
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
      await answer(tester, 'The folder', () => opened.isNotEmpty);
      expect(opened.single, contains('/Downloads'));
      await tester.pump(noticeFade);
    },
  );
}
