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

class _SlowWrites() extends FakeSession {
  final writing = <Completer<void>>[];

  @override
  Future<void> terminalWrite(String terminal, String data) async {
    await super.terminalWrite(terminal, data);
    final written = Completer<void>();
    writing.add(written);
    await written.future;
  }
}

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

  test('an ended stream clears stale output and can attach again without closing the shell', () async {
    final session = FakeSession();
    final errors = <String>[];
    final terminal = ThreadTerminal(
      'term-1',
      session,
      onError: errors.add,
      onExit: () => fail('still running'),
    );
    addTearDown(terminal.dispose);
    await terminal.attach();
    session.emitTerminal('term-1', _event(.output, 'stale'));
    await session.terminalOutput.remove('term-1')!.close();
    final shown = terminal.controller.createFormatter(format: .plain);
    addTearDown(shown.dispose);
    expect(shown.format(), isNot(contains('stale')));
    expect(errors.single, contains('Terminal 1'));
    await terminal.attach();
    session.emitTerminal('term-1', _event(.output, 'fresh'));
    await pumpEventQueue();
    expect(shown.format(), contains('fresh'));
  });

  test(
    'a terminal that lost its host comes back and takes input again',
    () async {
      final session = FakeSession();
      final lost = <Future<void>>[];
      final terminal = ThreadTerminal(
        'term-1',
        session,
        onError: fail,
        onExit: () => fail('still running'),
        onLost: (_, back) => lost.add(back),
      );
      addTearDown(terminal.dispose);
      await terminal.attach();
      session.emitTerminal('term-1', _event(.snapshot, 'prompt'));
      session.terminalOutput['term-1']!.addError('offline');
      await pumpEventQueue();
      var back = false;
      unawaited(lost.single.then((_) => back = true));
      terminal.type('unsent');
      await pumpEventQueue();
      expect(back, isFalse);
      session.emitTerminal('term-1', _event(.snapshot, 'prompt again'));
      await pumpEventQueue();
      expect(back, isTrue);
      terminal.type('ls');
      await pumpEventQueue();
      expect(session.calls.where((call) => call.startsWith('terminal write')), [
        'terminal write term-1 "ls"',
      ]);
    },
  );

  test('typed keys reach the shell in their order', () async {
    final session = _SlowWrites();
    final terminal = ThreadTerminal(
      'term-1',
      session,
      onError: fail,
      onExit: () {},
    );
    addTearDown(terminal.dispose);
    await terminal.attach();
    Iterable<String> written() =>
        session.calls.where((call) => call.startsWith('terminal write'));
    'git'.split('').forEach(terminal.type);
    session.emitTerminal('term-1', _event(.output, 'prompt'));
    await pumpEventQueue();
    expect(written(), ['terminal write term-1 "git"']);
    terminal.type('!');
    await pumpEventQueue();
    expect(written(), hasLength(1));
    session.writing.single.complete();
    await pumpEventQueue();
    expect(written().last, 'terminal write term-1 "!"');
    session.writing.last.complete();
  });
}
