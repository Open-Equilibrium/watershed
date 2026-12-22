import 'dart:async';
import 'dart:typed_data';

import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/agents.dart';
import 'package:liquid/src/rust/api/events.dart';
import 'package:liquid/src/rust/api/handoff.dart';
import 'package:liquid/src/rust/api/session.dart';
import 'package:liquid/src/rust/api/thread.dart';
import 'package:liquid/src/session/session_state.dart';

import 'fake_backend.dart';
import 'sets_kit.dart' show hiring, hostSetsOf;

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

  testWidgets('a new thread beside the shown one follows the Default set', (
    tester,
  ) async {
    await start(tester);
    await state.openListed(listed('thread-1'));
    host
      ..hostSets = hostSetsOf(defaultSet: hiring.id)
      ..announceAgentChange();
    await tester.pump();
    expect(beside.thread.draft, isTrue);
    expect(beside.thread.tools.shown?.setId, hiring.id);
  });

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

  group('one thread in two views', () {
    Future<void> placeTwice() async {
      await state.openListed(listed('thread-1'));
      await beside.place(listed('thread-1'));
    }

    List<String> writes() => [
      for (final call in login.calls)
        if (RegExp('^(permissions|send) ').hasMatch(call)) call,
    ];

    BridgePermissions shownIn(SessionState view) =>
        view.thread.permissions.value;

    testWidgets('permissions turned down in one view stay down in the other', (
      tester,
    ) async {
      await start(tester);
      login.mode = BridgePermissions.fullAccess;
      await placeTwice();
      await beside.thread.setPermissions(BridgePermissions.supervised);
      expect(shownIn(state), BridgePermissions.supervised);
      expect(await beside.thread.send('Careful'), isTrue);
      expect(await state.thread.send('Go on'), isTrue);
      expect(writes(), [
        'permissions supervised',
        'send Careful',
        'send Go on',
      ]);
    });

    testWidgets('permissions turned down but not sent yet survive the view '
        'they were chosen in', (tester) async {
      await start(tester);
      login.mode = BridgePermissions.fullAccess;
      await beside.place(listed('thread-1'));
      await beside.thread.setPermissions(BridgePermissions.supervised);
      await beside.dispose();
      await state.openListed(listed('thread-1'));
      expect(await state.thread.send('Go on'), isTrue);
      expect(writes(), ['permissions supervised', 'send Go on']);
    });

    testWidgets('only the view where more permissions were chosen turns them '
        'up', (tester) async {
      await start(tester);
      login.mode = BridgePermissions.supervised;
      await state.openListed(listed('thread-1'));
      await state.thread.setPermissions(BridgePermissions.fullAccess);
      await beside.place(listed('thread-1'));
      expect(shownIn(beside), BridgePermissions.supervised);
      expect(await beside.thread.send('From the Page'), isTrue);
      expect(shownIn(state), BridgePermissions.fullAccess);
      expect(await state.thread.send('From Messages'), isTrue);
      expect(shownIn(beside), BridgePermissions.fullAccess);
      expect(writes(), [
        'send From the Page',
        'permissions fullAccess',
        'send From Messages',
      ]);
    });

    testWidgets(
      'permissions turned down in one view while the other turns them '
      'up hold for the message on its way',
      (tester) async {
        await start(tester);
        login.mode = BridgePermissions.supervised;
        await placeTwice();
        await state.thread.setPermissions(BridgePermissions.fullAccess);
        final raising = login.gates['setPermissions'] = Completer();
        final sent = state.thread.send('Go on');
        await tester.pump();
        await beside.thread.setPermissions(BridgePermissions.supervised);
        raising.complete();
        expect(await sent, isTrue);
        expect(writes(), [
          'permissions fullAccess',
          'permissions supervised',
          'send Go on',
        ]);
        expect(shownIn(state), BridgePermissions.supervised);
        expect(shownIn(beside), BridgePermissions.supervised);
        expect(await state.thread.send('And on'), isTrue);
        expect(login.mode, BridgePermissions.supervised);
      },
    );

    testWidgets('permissions turned down while a picture uploads hold for its '
        'message', (tester) async {
      await start(tester);
      login.mode = BridgePermissions.fullAccess;
      await placeTwice();
      const annotation = BridgePreviewAnnotation(
        pageUrl: 'https://example.com',
        comment: 'Make this larger.',
        elements: [],
        regionCount: 0,
        strokeCount: 0,
        screenshot: 'page.png',
        styleChanges: [],
      );
      state.thread.annotate(
        annotation,
        send: false,
        screenshot: Uint8List.fromList([1]),
      );
      final uploading = host.gates['upload page.png'] = Completer();
      final sent = state.thread.send(
        'Look',
        previewAnnotations: const [annotation],
      );
      await tester.pump();
      await beside.thread.setPermissions(BridgePermissions.supervised);
      uploading.complete();
      expect(await sent, isTrue);
      expect(writes().first, 'permissions supervised');
    });

    testWidgets(
      'permissions turned down elsewhere are taken over, not undone',
      (tester) async {
        await start(tester);
        login.mode = BridgePermissions.fullAccess;
        await placeTwice();
        login.mode = BridgePermissions.supervised;
        expect(await beside.thread.send('Go on'), isTrue);
        expect(writes(), ['send Go on']);
        expect(shownIn(beside), BridgePermissions.supervised);
        expect(shownIn(state), BridgePermissions.supervised);
      },
    );

    testWidgets('a thread of an agent keeps permissions turned down in it', (
      tester,
    ) async {
      await start(tester);
      host.agentList = [
        agentOf(
          'news-bot',
          thread: 'thread-1',
          permissions: BridgePermissions.fullAccess,
        ),
      ];
      await state.agents.load();
      login.mode = BridgePermissions.supervised;
      await beside.place(listed('thread-1'));
      expect(await beside.thread.send('Go on'), isTrue);
      expect(writes(), ['send Go on']);
    });

    testWidgets('the model, its favorites, the tools, the name and the branch '
        'chosen in one view show in both', (tester) async {
      await start(tester);
      host.hostSets = hostSetsOf();
      await placeTwice();
      await tester.pump();
      final (shown, other) = (state.thread, beside.thread);
      await other.setModel(choiceOf('claude-haiku'));
      expect(shown.model.value, choiceOf('claude-haiku'));
      login.modelError = 'gone';
      await shown.setModel(choiceOf('gone'));
      expect(shown.model.value, choiceOf('claude-haiku'));

      BridgeModelFavorite star(String model) =>
          BridgeModelFavorite(provider: 'anthropic', model: model);
      await other.toggleFavorite(star('one'));
      await shown.toggleFavorite(star('two'));
      expect(host.favoriteList, unorderedEquals([star('one'), star('two')]));

      expect(await other.tools.pick(hiring.id), isTrue);
      expect(shown.tools.shown?.setId, hiring.id);

      await other.renameSession('Fix the login');
      expect(shown.sessionTitle.value, 'Fix the login');

      final before = shown.git.value;
      await other.setBranch('main');
      expect(shown.git.value, isNot(same(before)));
    });

    testWidgets('a moved thread opens again in both views', (tester) async {
      await start(tester);
      await placeTwice();
      await beside.moveThread(listed('thread-1'), '/work/other');
      expect(
        (state.thread.root, beside.thread.root),
        ('/work/other', '/work/other'),
      );
      expect((state.thread.session, beside.thread.session), (login, login));
    });

    testWidgets('a message to another agent shows in both views', (
      tester,
    ) async {
      await start(tester);
      host.agentList = [agentOf('news-bot', thread: 'thread-2')];
      await state.agents.load();
      await placeTwice();
      await tester.pump();
      host.mentionList = const [
        BridgeMention(
          agent: 'agent-news-bot',
          name: 'news-bot',
          title: 'news-bot',
          icon: '',
          thread: 'thread-2',
          message: 'msg-1',
          text: 'Any news?',
          createdMs: 0,
          answered: true,
          answer: 'None',
        ),
      ];
      expect(await beside.thread.send('@news-bot Any news?'), isTrue);
      expect(state.thread.mentions.value, hasLength(1));
      expect(beside.thread.mentions.value, hasLength(1));
    });
  });

  testWidgets('leaving a thread for another one happens in Messages, never in '
      'the second session', (tester) async {
    await start(tester);
    await placeBoth();
    var shown = 0;
    state.showThread = () => shown++;
    await beside.openHandoffTarget(
      const BridgeHandoff(
        state: BridgeHandoffState.departed,
        handoffId: 'handoff-1',
        environmentId: fakeEnvironment,
        label: 'Studio',
        threadId: 'thread-1',
      ),
    );
    expect((state.thread.key.thread, shown), ('thread-1', 1));
    beside.agents.compose();
    expect((state.agents.composing.value, shown), (true, 2));
    expect(beside.agents.composing.value, isFalse);
    beside.thread.model.value = choiceOf('claude-haiku');
    final next = beside.newSession(start: (address: null, root: '/work/other'));
    expect((next, shown), (state.thread, 3));
    expect(next.model.value, choiceOf('claude-haiku'));
    expect(beside.thread.key.thread, 'thread-2');
  });

  testWidgets('deleting from the second session leaves Messages alone unless '
      'it shows that thread', (tester) async {
    await start(tester);
    await placeBoth();
    var shown = 0;
    state.showThread = () => shown++;
    await beside.delete(listed('thread-2'), worktree: false);
    expect((state.thread.key.thread, shown), ('thread-1', 0));
    await beside.delete(listed('thread-1'), worktree: false);
    expect((state.thread.draft, shown), (true, 0));
  });

  testWidgets('a removed project is no start of either session', (
    tester,
  ) async {
    await start(tester);
    state.chooseStartRoot(acmeRoot);
    beside.chooseStartRoot(acmeRoot);
    await beside.removeProject(acmeRoot);
    expect((state.startRoot.value, beside.startRoot.value), (null, null));
  });

  testWidgets('a side chat asked for on a Page opens beside its own thread', (
    tester,
  ) async {
    await start(tester);
    await placeBoth();
    final sides = state.sideChats = _Sides();
    expect(await beside.thread.startSideChat(), isTrue);
    await tester.pump();
    expect(state.open.value.thread, 'thread-2');
    expect(tests.sideChats, hasLength(1));
    expect(login.sideChats, isEmpty);
    expect(sides.opened, [('thread-2', tests.sideChats.single)]);
  });
}

class _Sides implements SideChats {
  final opened = <(String?, String)>[];

  @override
  void openSideChat(ThreadKey of, String thread, {bool subagent = false}) =>
      opened.add((of.thread, thread));

  @override
  void openLinkedThread(ThreadKey of, String environment, String thread) =>
      opened.add((of.thread, thread));

  @override
  void dropSideChat(ThreadKey of, String thread) =>
      opened.remove((of.thread, thread));

  @override
  bool holdsSideChat(ThreadKey of, String thread) =>
      opened.contains((of.thread, thread));
}
