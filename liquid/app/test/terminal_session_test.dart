import 'dart:async';
import 'dart:convert';

import 'package:flutter_test/flutter_test.dart';
import 'package:flterm/flterm.dart';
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

List<String> _writes(FakeSession session) =>
    session.calls.where((call) => call.startsWith('terminal write')).toList();

String _screen(ThreadTerminal terminal) {
  final formatter = terminal.controller.createFormatter(
    format: FormatterFormat.plain,
  );
  try {
    return formatter.format();
  } finally {
    formatter.dispose();
  }
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  test('typed input waits for the shell\'s first output, then reaches the '
      'shell in order', () async {
    final session = FakeSession();
    final terminal = ThreadTerminal('term-1', session, onError: (_) {});
    addTearDown(terminal.close);
    await terminal.open();

    terminal.controller.sendText('ls');
    await pumpEventQueue();
    expect(_writes(session), isEmpty);

    session.emitTerminal('term-1', _event(BridgeTerminalKind.output, '% '));
    await pumpEventQueue();
    terminal.controller.sendText(' -la\n');
    await pumpEventQueue();
    expect(_writes(session), [
      'terminal write term-1 ${jsonEncode('ls')}',
      'terminal write term-1 ${jsonEncode(' -la\n')}',
    ]);
  });

  test(
    'a terminal closed while its shell opens stops that shell too',
    () async {
      final session = FakeSession()..openGate = Completer<void>();
      final terminal = ThreadTerminal('term-1', session, onError: (_) {});
      final opening = terminal.open();
      await pumpEventQueue();
      await terminal.close();
      session.openGate!.complete();
      await opening;
      expect(
        session.calls.where((call) => call == 'terminal close term-1'),
        hasLength(2),
      );
    },
  );

  test('a snapshot replaces what the terminal shows', () async {
    final session = FakeSession();
    final terminal = ThreadTerminal('term-1', session, onError: (_) {});
    addTearDown(terminal.close);
    await terminal.open();

    session.emitTerminal(
      'term-1',
      _event(BridgeTerminalKind.snapshot, 'old\r\n'),
    );
    session.emitTerminal(
      'term-1',
      _event(BridgeTerminalKind.snapshot, 'new\r\n'),
    );
    await pumpEventQueue();
    expect(_screen(terminal), contains('new'));
    expect(_screen(terminal), isNot(contains('old')));
  });

  test('the shell\'s history and output are drawn in the terminal', () async {
    final session = FakeSession();
    final terminal = ThreadTerminal('term-1', session, onError: (_) {});
    addTearDown(terminal.close);
    await terminal.open();

    session.emitTerminal(
      'term-1',
      _event(BridgeTerminalKind.snapshot, 'yesterday\r\n'),
    );
    session.emitTerminal('term-1', _event(BridgeTerminalKind.output, 'today'));
    await pumpEventQueue();
    expect(_screen(terminal), contains('yesterday'));
    expect(_screen(terminal), contains('today'));
  });

  test('a resize of the view reaches the shell with its new size', () async {
    final session = FakeSession();
    final terminal = ThreadTerminal('term-1', session, onError: (_) {});
    addTearDown(terminal.close);
    await terminal.open();

    await terminal.resize(100, 30);
    expect(session.calls, contains('terminal resize term-1 100x30'));
  });

  test(
    'closing a terminal closes its shell and stops its output stream',
    () async {
      final session = FakeSession();
      final terminal = ThreadTerminal('term-1', session, onError: (_) {});
      await terminal.open();

      await terminal.close();
      expect(session.calls, contains('terminal close term-1'));
      expect(session.calls, contains('terminal stop term-1'));
    },
  );

  test('a host error is reported with the terminal it belongs to', () async {
    final session = FakeSession();
    final reported = <String>[];
    final terminal = ThreadTerminal('term-1', session, onError: reported.add);
    addTearDown(terminal.close);
    await terminal.open();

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
