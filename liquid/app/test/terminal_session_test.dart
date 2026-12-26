import 'dart:async';
import 'dart:convert';

import 'package:flterm/flterm.dart' show TerminalController;
import 'package:flutter_test/flutter_test.dart';
import 'package:libghostty/libghostty.dart' show LibGhostty;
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

class _SizedSession() extends FakeSession {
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

    session.emitTerminal('term-1', _event(.error, 'the shell exited early'));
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

  test('a terminal keeps ten thousand lines of output', () async {
    final session = FakeSession();
    final terminal = ThreadTerminal(
      'term-1',
      session,
      onError: fail,
      onExit: () {},
    );
    addTearDown(terminal.close);
    await terminal.attach();

    session.emitTerminal('term-1', _event(.output, 'line\r\n' * 10000));
    await pumpEventQueue();
    expect(terminal.controller.totalRows, greaterThanOrEqualTo(10000));
  });

  test('a very wide terminal keeps its text style when a program moves the '
      'screen into the scrollback', () {
    final terminal = ThreadTerminal(
      'term-1',
      FakeSession(),
      onError: fail,
      onExit: () {},
    );
    addTearDown(terminal.dispose);
    for (final lines in [155, 260]) {
      final wide = TerminalController(
        config: terminal.controller.config.copyWith(cols: 450, rows: 60),
      );
      addTearDown(wide.dispose);
      void write(String text) => wide.write(utf8.encode(text));
      write('x\r\n' * lines);
      write('\x1b[H\x1b[1m\x1b[22J\x1b[Hbold');
      final shown = wide.createFormatter(format: .html);
      addTearDown(shown.dispose);
      expect(shown.format(), matches(RegExp('font-weight: ?bold[^<]*>bold')));
    }
  });

  test('a picture in the output is dropped before it is unpacked', () async {
    final session = FakeSession();
    final terminal = ThreadTerminal(
      'term-1',
      session,
      onError: fail,
      onExit: () {},
    );
    addTearDown(terminal.close);
    await terminal.attach();
    var unpacked = 0;
    LibGhostty.setPngDecoder((png) {
      unpacked++;
      return null;
    });
    addTearDown(LibGhostty.clearPngDecoder);

    const png =
        'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAAAAAA6fptVAAAACklEQVR4nGNgAAAAAgAB'
        'SK+kcQAAAABJRU5ErkJggg==';
    session.emitTerminal(
      'term-1',
      _event(.output, '\x1b_Ga=T,f=100,i=7;$png\x1b\\after'),
    );
    await pumpEventQueue();
    expect(unpacked, 0);
    final shown = terminal.controller.createFormatter(format: .plain);
    addTearDown(shown.dispose);
    expect(shown.format(), contains('after'));
  });
}
