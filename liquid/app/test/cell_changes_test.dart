import 'dart:async';
import 'dart:math';
import 'dart:ui' show AppExitResponse;

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/shell.dart';
import 'package:liquid/src/rust/api/automation.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/rust/api/media.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/theme/theme.dart';
import 'package:liquid/src/workspace/cell_pickers.dart';
import 'package:liquid/src/workspace/cell_values.dart';
import 'package:liquid/src/workspace/follow.dart';
import 'package:liquid/src/workspace/page_views.dart';
import 'package:liquid/src/workspace/row_fields.dart';
import 'package:liquid/src/workspace/table_cells.dart';
import 'package:liquid/src/workspace/table_data.dart';
import 'package:liquid/src/workspace/workspace_state.dart' show query;

import 'automations_test.dart' show addAutomation;
import 'core_kit.dart';
import 'focus_kit.dart';
import 'pasted_keys_kit.dart' show pasteInto;

import 'package:liquid/src/rust/third_party/liquid_core.dart';

BridgeField _field(
  String id,
  String name,
  FieldKind kind, [
  List<BridgeOption> options = const [],
  bool several = false,
]) => BridgeField(
  id: id,
  name: name,
  kind: kind,
  options: options,
  several: several,
  formula: '',
);

final _fields = [
  _field('name', 'Name', .text),
  _field('tags', 'Tags', .select, const [
    BridgeOption(id: 'red', name: 'red', color: 1),
    BridgeOption(id: 'green', name: 'green', color: 2),
  ], true),
  _field('state', 'State', .select, const [
    BridgeOption(id: 'open', name: 'Open', color: 1),
    BridgeOption(id: 'shut', name: 'Shut', color: 2),
  ]),
  _field('files', 'Files', .file),
  _field('due', 'Due', .date),
  _field('cost', 'Cost', .number),
];

void main() {
  final kit = CoreKit();
  late ValueNotifier<bool> cardOpen;

  String table() => kit.core.tables.single.id;

  Future<void> show(WidgetTester tester) async {
    cardOpen = ValueNotifier(true);
    addTearDown(cardOpen.dispose);
    await kit.show(tester, [
      TablePart([namedRow(1), namedRow(2)], fields: _fields),
    ]);
    await tester.binding.setSurfaceSize(const Size(2200, 900));
    await tester.pumpWidget(
      MaterialApp(
        theme: liquidTheme(.light),
        home: Row(
          children: [
            Expanded(child: AgentShell(state: null, workspace: kit.workspace)),
            SizedBox(
              width: 360,
              child: Material(
                child: ValueListenableBuilder(
                  valueListenable: cardOpen,
                  builder: (_, open, _) => open
                      ? _Card(kit, table(), kit.id('r1'))
                      : const SizedBox.shrink(),
                ),
              ),
            ),
          ],
        ),
      ),
    );
    await tester.pumpAndSettle();
  }

  final card = find.byType(RowFields);
  final cardText = inside(find.byType(_Card), find.byType(TextField)).first;
  Finder inTable(String field, [String row = 'r1']) =>
      kit.inTable(find.byKey(ValueKey('cell ${kit.id(row)} ${kit.id(field)}')));
  Finder pickIn(String field) => find.byKey(Key('pick ${kit.id(field)}'));

  Object? said(BridgeCell? cell) => switch (cell) {
    null => null,
    BridgeCell(kind: .files) => [for (final file in cell.files) file.name],
    BridgeCell(kind: .number) => cell.number,
    BridgeCell(kind: .text || .date) => cell.text,
    _ => [for (final value in heldValues(cell)) kit.nameOf(value)].join(' '),
  };

  Object? stored(String field, [String row = 'r1']) => said(
    cellOf(
      kit.core.rowsOf(table()).firstWhere((held) => held.id == kit.id(row)),
      kit.id(field),
    ),
  );

  Object? shown(WidgetTester tester, String field) => said(
    tester.widget<CellView>(inside(inTable(field), find.byType(CellView))).cell,
  );

  String typed(WidgetTester tester) =>
      tester.widget<TextField>(cardText).controller!.text;

  final editor = inside(
    find.byKey(const Key('cell editor')),
    find.byType(TextField),
  );

  Future<void> edit(WidgetTester tester, String field) async {
    await tap(tester, inTable('name', 'r2'));
    await tap(tester, inTable(field));
    await key(tester, .enter);
  }

  final option = find.byKey(const Key('select picker'));

  Future<void> choose(WidgetTester tester, String state) async {
    await tap(tester, pickIn('state'));
    await tap(tester, inside(option, find.text(state)).last);
  }

  Future<void> toggle(
    WidgetTester tester,
    String tag, {
    bool inCard = true,
  }) async {
    await (inCard ? tap(tester, pickIn('tags')) : edit(tester, 'tags'));
    await tap(tester, inside(option, find.text(tag)).last);
    await key(tester, .escape);
  }

  Future<void> setBoth(WidgetTester tester, String state) async {
    await tap(tester, inTable('name', 'r2'));
    await tap(tester, inTable('name'));
    await chord(tester, .shiftLeft, .space);
    await tap(tester, find.byKey(ValueKey('pick ${kit.id('r2')}')));
    await tap(tester, find.byKey(const Key('set field')));
    await tap(tester, find.byKey(ValueKey('set field ${kit.id('state')}')));
    final value = find.byKey(ValueKey('set value ${kit.id(state)}'));
    await tester.ensureVisible(value);
    await tester.pumpAndSettle();
    await tap(tester, inside(value, find.byType(Text)));
    await key(tester, .escape);
    await key(tester, .escape);
  }

  Future<bool?> leave(WidgetTester tester) async {
    bool? free;
    unawaited(kit.workspace.mayClose(() {}).then((may) => free = may));
    await tester.pumpAndSettle();
    return free;
  }

  Future<AppExitResponse?> quit(WidgetTester tester) async {
    AppExitResponse? answer;
    unawaited(
      tester.binding.handleRequestAppExit().then((given) => answer = given),
    );
    await tester.pumpAndSettle();
    return answer;
  }

  Future<void> drop(WidgetTester tester, String name) async {
    final path = kit.core.file(name, name.codeUnits);
    final block = kit.workspace.currentPage.value!.cellDrops.values.single;
    unawaited(
      block.drop([
        .file(name, path, name.length),
      ], tester.getCenter(inTable('files'))),
    );
    await tester.pumpAndSettle();
  }

  BridgeMedia media(String name) => BridgeMedia(
    name: name,
    mediaType: 'text/plain',
    attachment: kit.core.now(
      (bridge) => bridge.addBytes(bytes: name.codeUnits),
    ),
    size: name.length,
  );

  void hold() => kit.core.gate = Completer<void>();

  Future<void> release(WidgetTester tester) async {
    final gate = kit.core.gate!;
    kit.core.gate = null;
    gate.complete();
    await tester.pumpAndSettle();
  }

  final unsaved = find.byKey(const Key('unsaved value'));
  Finder offered(String action) => inside(unsaved, find.text(action));

  void elsewhere(String text) => kit.change(
    mutation(
      .setCell,
      block: table(),
      row: kit.id('r1'),
      field: kit.id('name'),
      cell: cell(.text, text: text),
    ),
  );

  testWidgets('a delayed clear keeps a later edit until retry', (tester) async {
    await show(tester);
    await tap(tester, inTable('name', 'r2'));
    await tap(tester, inTable('name'));
    hold();
    await key(tester, .backspace);
    elsewhere('theirs');
    await release(tester);
    expect(stored('name'), 'theirs');
    expect(await leave(tester), isFalse);
    await tap(tester, offered('Try again'));
    expect(stored('name'), isNull);
  });

  testWidgets('a second window changing back still counts as a write', (
    tester,
  ) async {
    await show(tester);
    final original = stored('name')! as String;
    await edit(tester, 'name');
    await tester.enterText(editor, 'mine');
    elsewhere('theirs');
    elsewhere(original);
    await tester.pumpAndSettle();
    await key(tester, .tab);
    expect(stored('name'), original);
    expectOne(offered('Try again'));
  });

  testWidgets('combined review grid preserves the later stored value', (
    tester,
  ) async {
    await show(tester);
    await edit(tester, 'name');
    await tester.enterText(editor, 'mine');
    hold();
    await key(tester, .tab);
    elsewhere('theirs');
    expect(stored('name'), 'theirs');
    await release(tester);
    expect(stored('name'), 'theirs');
    expectOne(offered('Try again'));
    expect(await leave(tester), false);
    await tap(tester, offered('Try again'));
    expect(stored('name'), 'mine');
  });

  testWidgets('combined review grid keeps refused text before closing', (
    tester,
  ) async {
    await show(tester);
    await edit(tester, 'name');
    await tester.enterText(editor, 'mine');
    kit.core.refuseNext = 1;
    await key(tester, .tab);
    expect(stored('name'), isNot('mine'));
    expect(await leave(tester), false);
    await tap(tester, offered('Try again'));
    expect(stored('name'), 'mine');
  });

  testWidgets('review long conflict keeps recovery buttons reachable', (
    tester,
  ) async {
    await show(tester);
    hold();
    await tester.enterText(cardText, 'mine');
    await submitField(tester);
    elsewhere('a line of text ' * 155);
    await release(tester);
    expect(
      [
        for (final label in ['Try again', 'Discard change'])
          offered(label).hitTestable().evaluate().length,
      ],
      [1, 1],
    );
  });

  for (final (multi, typed) in [(true, ''), (false, ''), (false, '42')]) {
    testWidgets(
      'review retyped field protects the stored value ($multi, "$typed")',
      (tester) async {
        await show(tester);
        final cost = inside(card, find.byType(TextField)).last;
        await tester.enterText(cost, '7');
        await submitField(tester);
        expect(stored('cost'), 7);
        hold();
        await tester.enterText(cost, typed);
        await submitField(tester);
        final id = kit.id('cost');
        void set(BridgeCell value) => kit.change(
          mutation(
            .setCell,
            block: table(),
            row: kit.id('r1'),
            field: id,
            cell: value,
          ),
        );
        set(emptyValue);
        kit.change(
          mutation(
            .setFieldKind,
            block: table(),
            field: id,
            fieldKind: multi ? .select : .checkbox,
          ),
        );
        if (multi) {
          kit.change(
            mutation(.setFieldSeveral, block: table(), field: id, on: true),
          );
          final options = [
            for (final label in ['Approved', 'Reviewed'])
              kit
                  .change(
                    mutation(
                      .addOption,
                      block: table(),
                      field: id,
                      text: label,
                      color: 1,
                    ),
                  )
                  .option!,
          ];
          set(optionsValue(options));
        } else {
          set(checkedValue(true));
        }
        await release(tester);
        expectNone(offered('Try again'));
        if (typed.isNotEmpty) {
          expectOne(
            inside(
              unsaved,
              find.byWidgetPredicate(
                (w) => w is SelectableText && w.data == typed,
              ),
            ),
          );
        }
        await tap(tester, offered('Discard change'));
        final current = cellOf(
          kit.core
              .rowsOf(table())
              .firstWhere((held) => held.id == kit.id('r1')),
          id,
        )!;
        expect(multi ? current.options.length == 2 : current.checked, isTrue);
      },
    );
  }

  testWidgets('a file added elsewhere stays when another one follows', (
    tester,
  ) async {
    await show(tester);
    hold();
    await drop(tester, 'mine.txt');
    kit.change(
      mutation(
        .setCell,
        block: table(),
        row: kit.id('r1'),
        field: kit.id('files'),
        cell: filesValue([media('theirs.txt')]),
      ),
    );
    await release(tester);
    expect(stored('files'), unorderedEquals(['theirs.txt', 'mine.txt']));
    expect(shown(tester, 'files'), stored('files'));
  });

  testWidgets('a file still copied when its Table closes is added', (
    tester,
  ) async {
    await show(tester);
    final copying = kit.core.uploadGate = Completer<void>();
    await drop(tester, 'late.txt');
    kit.workspace.open.value = null;
    await tester.pumpAndSettle();
    copying.complete();
    await kit.workspace.drain();
    expect(stored('files'), ['late.txt']);
  });

  testWidgets('a new option is chosen although its card closed, and gives way '
      'to a later choice', (tester) async {
    await show(tester);
    for (final (name, chosen) in [('Later', 'Open'), ('Done', 'Done')]) {
      hold();
      await tap(tester, pickIn('state'));
      await typeInto(tester, inside(option, find.byType(TextField)), name);
      await key(tester, .enter);
      if (chosen == name) {
        cardOpen.value = false;
      } else {
        await choose(tester, chosen);
      }
      await tester.pump();
      await release(tester);
      final state = kit.core
          .database(table())
          .fields
          .firstWhere((field) => field.id == kit.id('state'));
      final held = cellOf(kit.core.rowsOf(table()).first, state.id)?.text;
      expect(
        state.options.firstWhere((known) => known.id == held).name,
        chosen,
      );
    }
  });

  testWidgets('nothing is written once Liquid has closed the Workspace', (
    tester,
  ) async {
    await show(tester);
    await kit.workspace.drain();
    await tester.enterText(cardText, 'late');
    await submitField(tester);
    expect(stored('name'), 'Row 1');
  });

  for (final quits in [false, true]) {
    testWidgets('a change of selected rows keeps its place while Liquid '
        'finds them, ${quits ? 'and quitting waits for it' : 'before a later '
                  'one'}', (tester) async {
      await show(tester);
      final finding = kit.core.holds['row_ids'] = Completer();
      await setBoth(tester, 'open');
      if (quits) {
        expect(await leave(tester), null);
      } else {
        await choose(tester, 'Shut');
      }
      expect(stored('state'), null);
      finding.complete();
      await tester.pumpAndSettle();
      expect(
        (stored('state'), stored('state', 'r2')),
        (quits ? 'open' : 'shut', 'open'),
      );
    });
  }

  for (final fail in [false, true]) {
    testWidgets('review saves two grid edits refused=$fail', (tester) async {
      await show(tester);
      hold();
      for (final text in ['one', 'two']) {
        await edit(tester, 'name');
        await tester.enterText(editor, text);
        await key(tester, .tab);
      }
      if (fail) kit.core.refuseNext = 1;
      await release(tester);
      expect(stored('name'), 'two');
      expect(await leave(tester), isTrue);
    });
  }

  testWidgets('a later edit survives a failed write to the same cell', (
    tester,
  ) async {
    await show(tester);
    hold();
    for (final name in ['first', 'second']) {
      await tester.enterText(cardText, name);
      await submitField(tester);
    }
    kit.core.refuseNext = 1;
    final left = kit.workspace.mayClose(() {});
    await release(tester);
    expect(stored('name'), 'second');
    expect(await left, isTrue);
  });

  for (final gone in ['row', 'field']) {
    testWidgets('delete $gone', (tester) async {
      await show(tester);
      cardOpen.value = false;
      await tester.pumpAndSettle();
      await edit(tester, 'name');
      await tester.enterText(editor, 'lost draft');
      hold();
      await key(tester, .tab);
      if (gone == 'row') {
        kit.change(mutation(.removeRow, block: table(), row: kit.id('r1')));
      } else {
        kit.change(
          mutation(.removeField, block: table(), field: kit.id('name')),
        );
      }
      await release(tester);
      expect(stored('cost', 'r2'), isNull);
      final blocked = await leave(tester);
      await tester.pumpAndSettle();
      final draft = find.textContaining('lost draft', findRichText: true);
      expect(
        (blocked, draft.evaluate().isNotEmpty, unsaved.evaluate().length),
        (false, true, 1),
      );
      await tap(tester, offered('Discard change'));
      expect(await leave(tester), isTrue);
    });
  }

  testWidgets('foreign before two saves', (tester) async {
    await show(tester);
    hold();
    for (final text in ['one', 'two']) {
      await edit(tester, 'name');
      await tester.enterText(editor, text);
      await key(tester, .tab);
    }
    elsewhere('theirs');
    await release(tester);
    expect(
      (stored('name'), typed(tester), await leave(tester)),
      ('theirs', 'two', false),
    );
    await tap(tester, offered('Try again'));
    expect(stored('name'), 'two');
  });

  for (final gridFirst in [true, false]) {
    testWidgets(
      'Undo and Redo follow both editors with grid first $gridFirst',
      (tester) async {
        await show(tester);
        hold();
        for (final grid in [gridFirst, !gridFirst]) {
          if (grid) {
            await edit(tester, 'name');
            await tester.enterText(editor, 'grid');
            await tap(tester, inTable('name', 'r2'));
          } else {
            await tester.enterText(cardText, 'card');
            await submitField(tester);
          }
        }
        await release(tester);
        final last = gridFirst ? 'card' : 'grid';
        expect(
          (stored('name'), typed(tester), await leave(tester)),
          (last, last, true),
        );
        await kit.workspace.undo();
        await tester.pumpAndSettle();
        expect(stored('name'), gridFirst ? 'grid' : 'card');
        await kit.workspace.undo();
        await tester.pumpAndSettle();
        expect(stored('name'), 'Row 1');
        await kit.workspace.redo();
        await kit.workspace.redo();
        await tester.pumpAndSettle();
        expect(stored('name'), last);
      },
    );
  }
  for (final agent in [true, false]) {
    testWidgets(
      "a grid edit keeps a later write by an ${agent ? 'agent' : 'Automation'}",
      (tester) async {
        await show(tester);
        if (agent) {
          kit.core.allowAgent();
        } else {
          final id = addAutomation(
            kit,
            'Change',
            trigger: BridgeTrigger(
              kind: .fieldChanged,
              table: table(),
              field: kit.id('cost'),
            ),
            steps: [
              BridgeStep(
                kind: .set_,
                field: kit.id('name'),
                value: cell(.text, text: 'outside'),
                cells: const [],
              ),
            ],
          );
          kit.core.switchTo(id, on: true);
        }
        await tester.pumpAndSettle();
        await edit(tester, 'name');
        await tester.enterText(editor, 'mine');
        if (agent) {
          kit.core.agent('row set', {
            'table': table(),
            'rows': [kit.id('r1')],
            'set': ['Name=outside'],
          });
        } else {
          kit.core.now(
            (b) => b.apply(
              mutation: mutation(
                .setCell,
                block: table(),
                row: kit.id('r1'),
                field: kit.id('cost'),
                cell: cell(.number, number: 8),
              ),
            ),
          );
        }
        await tester.pumpAndSettle();
        expect(stored('name'), 'outside');
        await key(tester, .tab);
        expect((stored('name'), await leave(tester)), ('outside', false));
      },
    );
  }

  testWidgets('reopen table after refusal', (tester) async {
    await show(tester);
    cardOpen.value = false;
    await tester.pumpAndSettle();
    await edit(tester, 'name');
    await tester.enterText(editor, 'unwritten');
    hold();
    await key(tester, .tab);
    elsewhere('stored');
    await release(tester);
    final original = kit.workspace.open.value!;
    kit.workspace.open.value = null;
    await tester.pumpAndSettle();
    expect(await leave(tester), false);
    kit.workspace.open.value = original;
    await tester.pumpAndSettle();
    expect(shown(tester, 'name'), 'unwritten');
    expect(stored('name'), 'stored');
    await tap(tester, offered('Try again'));
    expect((stored('name'), await leave(tester)), ('unwritten', true));
  });

  testWidgets('a conflicting edit shows the stored value before retry', (
    tester,
  ) async {
    await show(tester);
    hold();
    await tester.enterText(cardText, 'mine');
    await submitField(tester);
    elsewhere('theirs');
    await release(tester);
    expect(stored('name'), 'theirs');
    expectOne(inside(unsaved, find.textContaining('theirs')));
    elsewhere('newer');
    await tap(tester, offered('Try again'));
    expect(stored('name'), 'newer');
    expectOne(inside(unsaved, find.textContaining('newer')));
    await tap(tester, offered('Try again'));
    expect(stored('name'), 'mine');
  });

  testWidgets('text Liquid cannot save keeps it open, and is saved on another '
      'try or discarded', (tester) async {
    await show(tester);
    await tester.enterText(cardText, 'typed');
    kit.core.refuse = 'the disk is full';
    expect(await quit(tester), AppExitResponse.cancel);
    expect((typed(tester), shown(tester, 'name')), ('typed', 'typed'));
    expectOne(inside(unsaved, find.textContaining('the disk is full')));
    await tap(tester, offered('Try again'));
    expectOne(unsaved);
    kit.core.refuse = null;
    await tap(tester, offered('Try again'));
    expectNone(unsaved);
    expect((stored('name'), await leave(tester)), ('typed', true));

    await tester.enterText(cardText, 'unwanted');
    kit.core.refuse = 'the disk is full';
    expect(await leave(tester), false);
    kit.core.refuse = null;
    await tap(tester, offered('Discard change'));
    expect((typed(tester), shown(tester, 'name')), ('typed', 'typed'));
    expect((await leave(tester), stored('name')), (true, 'typed'));
  });

  testWidgets('additions to one cell that are refused while leaving are all '
      'saved on another try', (tester) async {
    await show(tester);
    hold();
    await toggle(tester, 'red');
    await toggle(tester, 'green');
    await drop(tester, 'a');
    await drop(tester, 'b');
    kit.core.refuse = 'the disk is full';
    final left = kit.workspace.mayClose(() {});
    await release(tester);
    expect(await left, false);
    expect(shown(tester, 'files'), ['a', 'b']);
    kit.core.refuse = null;
    await tap(tester, offered('Try again'));
    expect((stored('tags'), '${stored('files')}'), ('red green', '[a, b]'));
    expect(await leave(tester), true);
  });

  testWidgets('discarding the failed part of a retry keeps the part saved', (
    tester,
  ) async {
    await show(tester);
    hold();
    await toggle(tester, 'red');
    await toggle(tester, 'green');
    kit.core.refuse = 'the disk is full';
    final left = kit.workspace.mayClose(() {});
    await release(tester);
    expect(await left, false);
    kit.core.refuse = null;
    kit.change(
      mutation(
        .removeOption,
        block: table(),
        field: kit.id('tags'),
        option: kit.id('green'),
      ),
    );
    await tester.pumpAndSettle();
    await tap(tester, offered('Try again'));
    expect(stored('tags'), 'red');
    await tap(tester, offered('Discard change'));
    expect((await leave(tester), stored('tags')), (true, 'red'));
  });

  testWidgets('one of two equal files is removed on its own', (tester) async {
    await show(tester);
    for (final name in ['same', 'other', 'same']) {
      await drop(tester, name);
    }
    expect(stored('files'), ['same', 'other', 'same']);
    hold();
    await edit(tester, 'files');
    await key(tester, .arrowDown);
    await key(tester, .arrowDown);
    await key(tester, .backspace);
    await key(tester, .escape);
    expect(shown(tester, 'files'), ['same', 'other']);
    await release(tester);
    expect(stored('files'), ['same', 'other']);
  });

  testWidgets('undo takes back the change still waiting, not the one before', (
    tester,
  ) async {
    await show(tester);
    await choose(tester, 'Open');
    hold();
    await choose(tester, 'Shut');
    unawaited(kit.workspace.undo());
    await tester.pumpAndSettle();
    await release(tester);
    expect((stored('state'), shown(tester, 'state')), ('open', 'open'));
  });

  testWidgets('a refused option shows the stored choice until retry', (
    tester,
  ) async {
    await show(tester);
    await choose(tester, 'Open');
    kit.core.refuseNext = 1;
    await choose(tester, 'Shut');
    expect(shown(tester, 'state'), 'open');
    expect(await leave(tester), isFalse);
    await tap(tester, offered('Try again'));
    expect(stored('state'), 'shut');
  });

  testWidgets('a number that does not fit keeps Liquid open', (tester) async {
    await show(tester);
    final cost = inside(card, find.byType(TextField)).last;
    await tester.enterText(cost, 'abc');
    await tap(tester, inTable('name'));
    expect(await leave(tester), false);
    expect(tester.widget<TextField>(cost).controller!.text, 'abc');
    await tester.enterText(cost, '7');
    expect(await leave(tester), true);
    expect(stored('cost'), 7);
  });

  for (final (how, end) in <(String, Future<void> Function(WidgetTester))>[
    ('Tab', (tester) => key(tester, .tab)),
    ('a click elsewhere', (tester) => tap(tester, inTable('name', 'r2'))),
    ('closing the card', (tester) async => cardOpen.value = false),
    ('quitting', (tester) async => expect(await leave(tester), true)),
    ('Escape', (tester) => key(tester, .escape)),
  ]) {
    testWidgets('a date typed in a card '
        '${how == 'Escape' ? 'goes with' : 'is kept by'} $how', (tester) async {
      await show(tester);
      await tap(tester, pickIn('due'));
      await tester.enterText(
        inside(find.byType(DatePicker), find.byType(TextField)),
        '2026-11-15',
      );
      await end(tester);
      await tester.pumpAndSettle();
      expect(stored('due'), how == 'Escape' ? null : '2026-11-15');
    });
  }

  testWidgets('Paste from the menu fills a card date before commit', (
    tester,
  ) async {
    await show(tester);
    await tap(tester, pickIn('due'));
    final date = inside(find.byType(DatePicker), find.byType(TextField));
    await pasteInto(tester, date, '2026-11-15', fromMenu: true);
    await key(tester, .enter);
    expect(stored('due'), '2026-11-15');
  }, variant: TargetPlatformVariant.only(.linux));

  for (final typed in [false, true]) {
    testWidgets('a time zone is chosen ${typed ? 'by typing' : 'by mouse'}', (
      tester,
    ) async {
      await show(tester);
      await tap(tester, pickIn('due'));
      final date = inside(find.byType(DatePicker), find.byType(TextField));
      await tester.enterText(date, '2026-11-15 09:00 [Europe/Vienna]');
      await tester.pumpAndSettle();
      await tap(tester, find.text('Vienna'));
      await tester.enterText(find.byKey(const Key('find time zone')), 'tokyo');
      await tester.pumpAndSettle();
      typed
          ? await key(tester, .enter)
          : await tap(tester, find.text('Asia/Tokyo'));
      await key(tester, .enter);
      expect(stored('due'), '2026-11-15T09:00[Asia/Tokyo]');
    });
  }

  testWidgets('a press outside a filter or a date leaves the focus where it '
      'went, and Escape on its own control closes it', (tester) async {
    await show(tester);
    await tester.binding.setSurfaceSize(const Size(2400, 1200));
    final filter = find.byKey(const Key('table filter'));
    FocusNode focusOf(Finder control) =>
        Focus.of(tester.element(inside(control, find.byType(Text)).first));
    for (final (control, popover) in [
      (filter, find.byKey(const Key('conditions'))),
      (pickIn('due'), find.byType(DatePicker)),
    ]) {
      await tap(tester, control);
      expectOne(popover);
      await tap(tester, cardText);
      expectNone(popover);
      expect(textIn(tester, cardText).focus.hasPrimaryFocus, isTrue);

      await tap(tester, control);
      expectOne(popover);
      final own = focusOf(control)..requestFocus();
      await tester.pumpAndSettle();
      expect(own.hasPrimaryFocus, isTrue);
      await key(tester, .escape);
      expectNone(popover);
      expect(own.hasPrimaryFocus, isTrue);
    }
  });

  testWidgets('the title of a row’s Page takes its place among the changes', (
    tester,
  ) async {
    await show(tester);
    await kit.workspace.openRow(table(), kit.id('r1'), write: true);
    await tester.pumpAndSettle();
    final title = find.byKey(const Key('page-title'));
    hold();
    await tester.enterText(title, 'titled');
    FocusManager.instance.primaryFocus!.unfocus();
    await tester.pumpAndSettle();
    final shown = typed(tester);
    kit.core.refuse = 'the disk is full';
    await release(tester);
    expect((shown, stored('name')), ('titled', 'Row 1'));
    await tester.enterText(title, 'again');
    expect(await quit(tester), AppExitResponse.cancel);
    expect(tester.widget<TextField>(title).controller!.text, 'again');
    expectOne(offered('Try again'));
  });

  for (final seed in [2, 3, 4]) {
    testWidgets('Table, card and core agree in whatever order changes are '
        'made, saved, refused and undone, $seed', (tester) async {
      await show(tester);
      final random = Random(seed);
      const fields = ['name', 'tags', 'state'];
      var core = {'name': 'Row 1', 'tags': '', 'state': ''};
      final past = <Map<String, String>>[];
      final waiting = <Map<String, String> Function(Map<String, String>)?>[];
      String? firstCardName;

      void settle({bool stored = false}) {
        while (waiting.isNotEmpty &&
            (stored || kit.core.gate == null || waiting.first == null)) {
          final next = waiting.removeAt(0)?.call(core);
          if (next == null) {
            core = past.removeLast();
          } else if (!mapEquals(next, core)) {
            past.add(core);
            core = next;
          }
        }
      }

      Map<String, String> seen() =>
          waiting.nonNulls.fold(core, (held, change) => change(held));

      void change(String field, String Function(String held) act) =>
          waiting.add((held) => {...held, field: act(held[field]!)});

      String inOrder(Object? held) =>
          ('${held ?? ''}'.split(' ')..sort()).join(' ').trim();

      Future<void> step(int kind, String fresh) async {
        final inCard = random.nextBool();
        switch (kind) {
          case 0:
            firstCardName = inCard && kit.core.gate != null && waiting.isEmpty
                ? fresh
                : null;
            change('name', (_) => fresh);
            if (!inCard) await edit(tester, 'name');
            await tester.enterText(inCard ? cardText : editor, fresh);
            inCard ? await submitField(tester) : await key(tester, .enter);
          case 1:
            final tag = random.nextBool() ? 'red' : 'green';
            final on = !seen()['tags']!.contains(tag);
            change(
              'tags',
              (held) => inOrder('${held.replaceAll(tag, '')} ${on ? tag : ''}'),
            );
            await toggle(tester, tag, inCard: inCard);
          case 2:
            final open = random.nextBool();
            change('state', (_) => open ? 'open' : 'shut');
            await choose(tester, open ? 'Open' : 'Shut');
          case 3 when past.isNotEmpty && !waiting.contains(null):
            waiting.add(null);
            unawaited(kit.workspace.undo());
            await tester.pumpAndSettle();
          case 4 when waiting.isEmpty:
            change('name', (_) => fresh);
            kit.change(
              mutation(
                .setCell,
                block: table(),
                row: kit.id('r1'),
                field: kit.id('name'),
                cell: textValue(.text, fresh),
              ),
            );
            settle(stored: true);
            await tester.pumpAndSettle();
          case 5 when kit.core.gate == null:
            hold();
          case 6 when kit.core.gate != null:
            final refuse = random.nextBool() && waiting.firstOrNull != null;
            if (refuse) {
              kit.core.refuseNext = 1;
              waiting.removeAt(0);
            }
            await release(tester);
            if (refuse && firstCardName != null) {
              expect(
                (typed(tester), shown(tester, 'name')),
                (firstCardName, firstCardName),
              );
              await tap(tester, cardText);
              await key(tester, .escape);
            }
            firstCardName = null;
        }
        settle();
      }

      for (var at = 0; at < 50; at++) {
        final kind = random.nextInt(7);
        await step(kind, 'n$at');
        final now = seen();
        expect(
          [
            for (final field in fields) inOrder(stored(field)),
            for (final field in fields) inOrder(shown(tester, field)),
            inOrder(typed(tester)),
          ],
          [...core.values, ...now.values, now['name']].map(inOrder),
          reason: 'step $at, kind $kind',
        );
      }
      change('name', (_) => 'at the end');
      await tester.enterText(cardText, 'at the end');
      final left = kit.workspace.mayClose(() {});
      if (kit.core.gate != null) await release(tester);
      await tester.pumpAndSettle();
      settle();
      expect((await left, stored('name')), (true, 'at the end'));
      expect(inOrder(stored('tags')), core['tags']);
    });
  }
}

class const _Card(final CoreKit kit, final String table, final String row)
    extends StatefulWidget {
  @override
  State<_Card> createState() => _CardState();
}

class _CardState() extends State<_Card> {
  late final _state = widget.kit.workspace;
  late final _views = PageViews(_state, '');
  late final StreamSubscription<BridgeChange> _followed;
  BridgeDatabase? _database;
  BridgeRow? _row;

  @override
  void initState() {
    super.initState();
    _followed = follow(
      _state.workspace,
      BridgeResource(kind: .table, block: widget.table),
    ).listen((_) => unawaited(_read()));
  }

  Future<void> _read() async {
    final database = await _state.read(query(.database, block: widget.table));
    final rows = await _state.read(
      query(.rows, block: widget.table, row: widget.row),
    );
    if (!mounted) return;
    setState(() {
      _database = database.database;
      _row = rows.rows.firstOrNull;
    });
  }

  @override
  void dispose() {
    unawaited(_followed.cancel());
    _views.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => switch ((_database, _row)) {
    (final database?, final row?) => RowFields(
      data: TableData(
        _views,
        widget.table,
        database: database,
        numbers: .decimalPattern('en_US'),
        days: 'en_US',
      ),
      row: row,
      fields: database.fields,
      group: this,
    ),
    _ => const SizedBox.shrink(),
  };
}
