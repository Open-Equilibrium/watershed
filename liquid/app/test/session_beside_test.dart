import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/events.dart';
import 'package:liquid/src/rust/api/thread.dart';
import 'package:liquid/src/session/session_state.dart';

import 'fake_backend.dart';

void main() {
  late FakeAgentHost host;
  late FakeSession login;
  late FakeSession tests;
  late SessionState state;
  late SessionState beside;

  Future<void> start(WidgetTester tester) async {
    host = FakeAgentHost()
      ..threadList = [
        threadOf('thread-1', title: 'Fix login'),
        threadOf('thread-2', title: 'Add tests'),
      ];
    login = host.sessions['thread-1'] = FakeSession()
      ..sessionTitle = 'Fix login';
    tests = host.sessions['thread-2'] = FakeSession()
      ..sessionTitle = 'Add tests';
    state = SessionState(host);
    await tester.pump();
    await state.loadStart();
    beside = SessionState.beside(state);
    addTearDown(state.dispose);
  }

  HostThread listed(String id) =>
      state.recent.value.firstWhere((listed) => listed.thread.id == id);

  Future<void> placeBoth() async {
    await state.openListed(listed('thread-1'));
    await beside.place(listed('thread-2'));
  }

  testWidgets('a second session follows its own thread on the same host', (
    tester,
  ) async {
    await start(tester);
    await placeBoth();
    tests.turnList = [turnOf(1, status: BridgeTurnStatus.running)];
    tests.emit(event(BridgeEventKind.turnStarted, 1, turn: 1));
    await tester.pump();
    expect(beside.thread.sessionTitle.value, 'Add tests');
    expect(beside.thread.status.value, RunStatus.running);
    expect(state.thread.sessionTitle.value, 'Fix login');
    expect(state.thread.status.value, RunStatus.idle);

    await beside.thread.send('Go on');
    expect(tests.calls, contains('send Go on'));
    await beside.dispose();
    expect(tests.closed, isTrue);
    expect((login.closed, host.closed), (false, false));
  });

  testWidgets('both sessions show a lost host and come back with it', (
    tester,
  ) async {
    await start(tester);
    await placeBoth();
    beside.failHost(null, 'gone');
    expect(state.sessionProblem.value, 'gone');
    expect(beside.sessionProblem.value, 'gone');

    final again = FakeAgentHost()
      ..threadList = host.threadList
      ..sessions.addAll({'thread-1': login, 'thread-2': tests});
    await state.addHost(null, again);
    await tester.pump();
    expect(again.calls, containsAll(['open thread-1', 'open thread-2']));
    expect(beside.sessionProblem.value, isNull);
    expect(beside.thread.session, isNotNull);
  });

  testWidgets('opening another thread from the second session shows it in the '
      'first', (tester) async {
    await start(tester);
    await placeBoth();
    var shown = 0;
    state.showThread = () => shown++;
    await beside.openThread('thread-3', root: acmeRoot);
    expect((state.thread.key.thread, shown), ('thread-3', 1));
    expect(beside.thread.key.thread, 'thread-2');

    await beside.thread.fork(1);
    await tester.pump();
    expect(shown, 2);
    expect(state.thread.key.thread, isNot('thread-3'));
    expect(beside.thread.key.thread, 'thread-2');
  });

  testWidgets('unsent text and files belong to the thread, wherever it is '
      'shown', (tester) async {
    await start(tester);
    await state.openListed(listed('thread-1'));
    state.composerDrafts.composer.text = 'First';
    await beside.place(listed('thread-1'));
    await tester.pump();
    expect(beside.composerDrafts.composer.text, 'First');
    expect(
      beside.composerDrafts.attachments,
      same(state.composerDrafts.attachments),
    );

    beside.composerDrafts.composer.value = const TextEditingValue(
      text: 'First, then',
      selection: TextSelection.collapsed(offset: 5),
    );
    expect(state.composerDrafts.composer.text, 'First, then');
    expect(beside.composerDrafts.composer.selection.baseOffset, 5);

    await state.openListed(listed('thread-2'));
    expect(state.composerDrafts.composer.text, isEmpty);
    await beside.dispose();
    await tester.pump();
    await state.openListed(listed('thread-1'));
    expect(state.composerDrafts.composer.text, 'First, then');
    state.composerDrafts.takeSent();
    await tester.pump();
  });

  testWidgets('a new thread starts in the project of the start page and leaves '
      'the first session alone', (tester) async {
    await start(tester);
    await beside.dispose();
    host.providerList = [providerOf()];
    state.chooseStartRoot(acmeRoot);
    await state.loadStart();
    await state.openListed(listed('thread-1'));
    beside = SessionState.beside(state);
    expect(beside.startRoot.value, acmeRoot);
    await beside.loadStart();
    expect(await beside.thread.send('Ship it'), isTrue);
    expect(host.startRoots, [acmeRoot]);
    expect(host.startThreads, [beside.thread.key.thread]);
    expect(beside.thread.key.environment, fakeEnvironment);
    expect(state.thread.key.thread, 'thread-1');
    await tester.pump();
  });
}
