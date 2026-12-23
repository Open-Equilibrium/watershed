import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/automation.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/rust/api/session.dart';
import 'package:liquid/src/workspace/cell_values.dart';
import 'package:liquid/src/workspace/pending_setup.dart';
import 'package:liquid/src/workspace/same_content.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'fake_workspace.dart' hide changed;
import 'row_agents_kit.dart';

void main() {
  const start = ['a', 'b', 'c'];
  late FakeWorkspace fake;
  late WorkspaceState state;
  late List<String> stored;
  late List<String> told;

  setUp(() {
    fake = FakeWorkspace();
    state = WorkspaceState(fake);
    addTearDown(state.dispose);
    stored = start;
    told = [];
    state.notify = (_, text, {undo, open}) => told.add(text);
  });

  PendingSetup<List<String>> pending(List<String> accepted, [Object? unread]) =>
      PendingSetup(
        state,
        'list',
        accepted,
        accepted,
        () async => unread == null ? [...stored] : throw unread,
      );

  Future<void> drop(
    int at, {
    Object? unread,
    Object? refused,
    Future<void>? until,
  }) => pending(start, unread).edit((now) => [...now]..removeAt(at), (
    next,
  ) async {
    await until;
    if (refused != null) throw refused;
    stored = next;
  });

  test(
    'quick edits all count and the queue goes once its value shows',
    () async {
      await Future.wait([drop(0), drop(0)]);
      expect(told, isEmpty);
      expect(stored, ['c']);
      expect(pending(start).value, ['c']);
      expect(pending(stored).value, ['c']);
      expect(state.setups, isEmpty);
    },
  );

  for (final (why, unread, refused, elsewhere) in [
    ('the save is refused', null, 'refused', start),
    ('the stored setup cannot be read', 'unread', null, start),
    ('it changed elsewhere', null, null, ['c', 'b', 'a']),
  ]) {
    test('an edit goes with those behind it when $why', () async {
      stored = elsewhere;
      await Future.wait([
        for (final at in [0, 1])
          expectLater(
            drop(at, unread: unread, refused: refused),
            throwsA(anything),
          ),
      ]);
      expect(stored, elsewhere);
      expect(pending(start).value, elsewhere);
      expect(told.single, endsWith('Changes made after it were dropped too'));
      await drop(1);
      expect(stored, [elsewhere.first, elsewhere.last]);
    });
  }

  test('what follows an edit waits until it is read and written', () async {
    for (final (act, done) in [
      (state.undo, () => fake.undos),
      (state.redo, () => fake.redos),
      (() => state.keep(['a']), () => fake.kept.length),
      (() => state.revertChanges(['a']), () => fake.reverted.length),
      (() => state.press('t', 'r', 'f'), () => fake.pressed.length),
      (() => state.testAutomation('a'), () => fake.tested.length),
    ]) {
      stored = start;
      state.setups.clear();
      final write = Completer<void>();
      final edit = drop(0, until: write.future);
      final acted = act();
      await pumpEventQueue();
      expect(done(), 0);
      write.complete();
      await Future.wait([edit, acted]);
      expect(done(), 1);
    }
  });

  test('a setup is the same exactly when each part a save writes is', () {
    BridgeCell cell([String text = 'x']) => BridgeCell(
      kind: BridgeCellKind.text,
      text: text,
      number: 0,
      checked: false,
      files: [],
      links: [BridgeLinkedRow(id: text, name: '')],
    );
    BridgeAutomationSetup setup([int odd = -1]) => BridgeAutomationSetup(
      name: odd == 0 ? '' : 'n',
      trigger: BridgeTrigger(
        kind: BridgeTriggerKind.rowAdded,
        table: odd == 1 ? '' : 't',
      ),
      conditions: [
        for (final field in odd == 2 ? ['a', 'b'] : ['b', 'a'])
          BridgeFilter(
            field: field,
            matches: odd == 3 ? BridgeMatch.isNot : BridgeMatch.is_,
            value: odd == 4 ? cell('y') : cell(),
            until: odd == 5 ? 'u' : null,
          ),
      ],
      steps: [
        BridgeStep(
          kind: odd == 6 ? BridgeStepKind.set_ : BridgeStepKind.addRow,
          field: odd == 7 ? 'f' : null,
          value: odd == 8 ? null : cell(),
          table: odd == 9 ? 't' : null,
          cells: [
            BridgeStepCell(
              field: odd == 10 ? '' : 'f',
              value: odd == 11 ? cell('y') : cell(),
              from: odd == 12 ? 'f' : null,
            ),
          ],
          message: odd == 13 ? 'm' : null,
          template: odd == 14 ? 'p' : null,
          area: odd == 15 ? 'a' : null,
          parent: odd == 16 ? 'p' : null,
          row: odd == 17,
          assign: assignOf(
            host: odd == 18 ? 'h' : desk,
            task: odd == 19 ? 't' : '',
            permissions: odd == 20
                ? BridgePermissions.fullAccess
                : BridgePermissions.supervised,
            role: odd == 21 ? 'r' : null,
            area: odd == 22 ? 'a' : null,
            effort: odd == 23 ? 'high' : 'low',
          ),
        ),
      ],
    );
    BridgeTab tab([int odd = -1]) => BridgeTab(
      id: 'i',
      name: odd == 0 ? '' : 'n',
      layout: odd == 1 ? BridgeLayout.board : BridgeLayout.table,
      group: odd == 2 ? 'h' : 'g',
      groupUnit: odd == 3 ? BridgeGroupUnit.week : null,
      cards: odd == 4 ? null : [...'ab'.split('')],
      date: odd == 5 ? 'd' : null,
      week: odd == 6,
      sorts: [BridgeSort(field: 'f', descending: odd == 7)],
      filters: [
        if (odd != 8)
          BridgeFilter(field: 'f', matches: BridgeMatch.is_, value: cell()),
      ],
      folded: [if (odd != 9) numberValue(1)],
      totals: [
        if (odd == 10)
          const BridgeFieldTotal(field: 'f', total: BridgeTotal.sum),
      ],
    );
    expect(sameContent(tab(), tab(10)), isTrue);
    for (final (make, parts) in [(setup, 24), (tab, 10)]) {
      expect(sameContent(make(), make()), isTrue);
      for (var odd = 0; odd < parts; odd++) {
        expect(sameContent(make(), make(odd)), isFalse, reason: '$make $odd');
      }
    }
  });
}
