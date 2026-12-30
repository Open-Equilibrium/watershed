import 'dart:async';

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

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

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

  test('a host error names its terminal', () async {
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
    expect(reported.single, contains('Terminal 1'));
    session.emitTerminal('term-1', _event(.output, 'line\r\n' * 10000));
    await pumpEventQueue();
    expect(terminal.controller.totalRows, greaterThanOrEqualTo(10000));
  });

  test('a terminal takes no size before the host said that it runs', () async {
    final session = FakeSession();
    final terminal = ThreadTerminal(
      'term-1',
      session,
      onError: fail,
      onExit: () {},
      running: () => Completer<bool>().future,
    );
    addTearDown(terminal.dispose);
    unawaited(terminal.attach());
    await terminal.resize(100, 30);
    expect(session.calls, isEmpty);
  });
}
