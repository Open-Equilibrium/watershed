import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/launch.dart';

import 'fake_workspace.dart';

void main() {
  test('a Workspace whose channel is off says why when it starts', () async {
    final workspace = FakeWorkspace()
      ..offReason = 'another Liquid session serves the channel';
    final (_, problem) = await startWorkspace(workspace, show: false, layout: null);
    expect(
      problem,
      'The Workspace channel is off: another Liquid session serves the channel',
    );
  });
}
