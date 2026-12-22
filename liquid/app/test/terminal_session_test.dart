import 'dart:async';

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

class _SizedSession extends FakeSession {
  @override
  Stream<BridgeTerminalEvent> terminalEvents(
    String terminal, {
    required int cols,
    required int rows,
  }) {
    calls.add('terminal events $terminal ${cols}x$rows');
    return super.terminalEvents(terminal, cols: cols, rows: rows);
  }
}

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

  test('a restored terminal takes no size before the host said that it runs, '
      'and then the last one', () async {
    for (final runs in [true, false]) {
      final session = _SizedSession();
      final asked = Completer<bool>();
      final terminal = ThreadTerminal(
        'term-1',
        session,
        onError: fail,
        onExit: () {},
        running: () => asked.future,
      );
      addTearDown(terminal.dispose);
      final attached = terminal.attach();
      await terminal.resize(100, 30);
      expect(session.calls, isEmpty);
      asked.complete(runs);
      await attached;
      await terminal.resize(runs ? 100 : 90, 30);
      expect(session.calls, [
        if (runs) ...[
          'terminal events term-1 100x30',
          'terminal resize term-1 100x30',
        ],
      ]);
    }
  });
}
