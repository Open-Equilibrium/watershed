import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/liquid_skills.dart';
import 'package:liquid/src/session/session_state.dart';

import 'fake_backend.dart';

void main() {
  test('Liquid’s agent skills are installed at start, with no prompt or '
      'notice', () async {
    final state = SessionState(FakeAgentHost());
    addTearDown(state.dispose);
    var installs = 0;

    await installLiquidSkills(
      state,
      install: () async {
        installs++;
      },
    );

    expect(installs, 1);
    expect(state.notice.value, isNull);
    expect(state.notices.value, isEmpty);
  });

  test('a failed install is reported once in the status bar', () async {
    final state = SessionState(FakeAgentHost());
    addTearDown(state.dispose);

    await installLiquidSkills(
      state,
      install: () async => throw StateError('no host'),
    );

    expect(state.notice.value?.text, startsWith('Could not install'));
    expect(state.notices.value, hasLength(1));
  });
}
