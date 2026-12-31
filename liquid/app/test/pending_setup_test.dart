import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/workspace/cell_values.dart';
import 'package:liquid/src/workspace/pending_setup.dart';
import 'package:liquid/src/workspace/same_content.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'core_workspace.dart';

void main() {
  const start = ['a', 'b', 'c'];
  late CoreWorkspace core;
  late WorkspaceState state;
  late List<String> stored;
  late List<String> told;

  setUp(() {
    core = CoreWorkspace();
    state = WorkspaceState(core.bridge);
    addTearDown(state.dispose);
    stored = start;
    told = [];
    state.notify = (_, text, {undo, open, openLabel, until}) => told.add(text);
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
  }) => pending(start, unread).edit(
    (now) => [...now]..removeAt(at),
    (next) => () async {
      await until;
      if (refused != null) throw refused;
      stored = next;
    },
  );

  test('a filter range with another end is another filter', () {
    BridgeFilter until(String end) => BridgeFilter(
      field: 'f',
      matches: .is_,
      value: numberValue(1),
      until: end,
    );
    expect(sameContent(until('a'), until('b')), isFalse);
  });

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
}
