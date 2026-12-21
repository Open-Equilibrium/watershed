import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/workspace/pending_setup.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'fake_workspace.dart' hide changed;

void main() {
  test('each edit of a list keeps its place when an earlier one is '
      'refused', () async {
    final state = WorkspaceState(FakeWorkspace());
    addTearDown(state.dispose);
    const start = [
      ['a', 'b'],
      ['c'],
    ];

    Future<List<List<String>>> run(
      List<(int row, int? at, String? item)> edits,
    ) async {
      var stored = start;
      final pending = PendingSetup(state, () async => stored);
      var refuse = true;
      final runs = [
        for (final (row, at, item) in edits)
          () {
            final shown = pending.value(start);
            return pending.edit(
              (now, path) => changed(
                now,
                path.first,
                at == null
                    ? item == null
                          ? null
                          : (_) => [item]
                    : (kept) => changed(
                        kept!,
                        path.last,
                        item == null ? null : (_) => item,
                      ),
              ),
              (next) async {
                if (refuse) {
                  refuse = false;
                  throw 'refused';
                }
                stored = next;
              },
              path: [
                (list: 'rows', at: row, of: shown.length),
                if (at != null) (list: 'cells', at: at, of: shown[row].length),
              ],
              removes: item == null,
            );
          }().then((_) {}, onError: (Object _) {}),
      ];
      await Future.wait(runs);
      expect(pending.value(start), stored);
      return stored;
    }

    for (final (edits, left) in [
      (
        [(0, null, null), (0, 0, 'd')],
        [
          ['a', 'b'],
          ['d'],
        ],
      ),
      (
        [(0, 0, null), (0, 0, 'd'), (1, 0, 'e')],
        [
          ['a', 'd'],
          ['e'],
        ],
      ),
      (
        [(2, null, 'x'), (2, 0, 'y'), (3, null, 'z'), (0, null, null)],
        [
          ['c'],
          ['z'],
        ],
      ),
    ]) {
      expect(await run(edits), left, reason: '$edits');
    }
  });
}
