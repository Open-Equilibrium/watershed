import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/terminal.dart';
import 'package:liquid/src/terminal/thread_terminal.dart';

import 'fake_backend.dart';

BridgeTerminalEvent _event(BridgeTerminalKind kind, [String text = '']) =>
    BridgeTerminalEvent(
      kind: kind,
      text: text,
      status: '',
      hasRunningSubprocess: false,
    );

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  test('a host error is reported with the terminal it belongs to', () async {
    final session = FakeSession();
    final reported = <String>[];
    final terminal = ThreadTerminal(
      'term-1',
      session,
      onError: reported.add,
      onExit: () {},
    );
    addTearDown(terminal.close);
    await terminal.attach();

    session.emitTerminal(
      'term-1',
      _event(BridgeTerminalKind.error, 'the shell exited early'),
    );
    await pumpEventQueue();
    expect(reported, hasLength(1));
    expect(reported.single, contains('Terminal 1'));
    expect(reported.single, contains('the shell exited early'));
  });
}
