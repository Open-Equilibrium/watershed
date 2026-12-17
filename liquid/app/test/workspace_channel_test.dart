import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/launch.dart';
import 'package:liquid/src/session/session_state.dart';

import 'fake_workspace.dart';

void main() {
  test(
    'a liq link that cannot be made is a status notice of its own',
    () async {
      final workspace = FakeWorkspace()
        ..linkReason = 'Liquid could not link liq: the folder is a file';
      final (state, problem) = await startWorkspace(
        workspace,
        show: false,
        layout: null,
      );
      final sent = <(NoticeLevel, String)>[];
      state.notify = (level, text, {undo, open}) => sent.add((level, text));
      expect(problem, isNull);
      expect(sent, [
        (NoticeLevel.error, 'Liquid could not link liq: the folder is a file'),
      ]);
    },
  );
}
