import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/session/session_state.dart';

import 'fake_backend.dart';

void main() {
  test('a new thread with Liquid AI starts on the built-in agent with the request unchanged', () async {
    final host = FakeAgentHost();
    final state = SessionState(host);
    addTearDown(state.dispose);
    await state.loadStart();
    state.chooseStartRoot(acmeRoot);
    await state.newSession(builtIn: true);

    await state.send('Plan the trip');

    expect(host.calls.last, startsWith('start Plan the trip '));
    expect(host.calls.last, endsWith(' built-in'));
  });

  test('an ordinary new thread does not start on the built-in agent', () async {
    final host = FakeAgentHost();
    final state = SessionState(host);
    addTearDown(state.dispose);
    await state.loadStart();
    state.chooseStartRoot(acmeRoot);
    await state.newSession();

    await state.send('Plan the trip');

    expect(host.calls.last, isNot(endsWith('built-in')));
  });
}
