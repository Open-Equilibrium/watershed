import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/agents.dart';
import 'package:liquid/src/rust/api/handoff.dart';
import 'package:liquid/src/rust/api/session.dart';
import 'package:liquid/src/session/session_state.dart';

import 'fake_backend.dart';
import 'sets_kit.dart' show hiring, hostSetsOf;

void main() {
  late FakeAgentHost host;
  late FakeSession login;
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
    host.sessions['thread-2'] = FakeSession()..sessionTitle = 'Add tests';
    state = SessionState(host);
    await tester.pump();
    await state.loadStart();
    beside = .beside(state);
    addTearDown(state.dispose);
  }

  HostThread listed(String id) =>
      state.recent.value.firstWhere((listed) => listed.thread.id == id);

  testWidgets('a new thread beside the shown one follows the Default set', (
    tester,
  ) async {
    await start(tester);
    await state.openListed(listed('thread-1'));
    host
      ..hostSets = hostSetsOf(defaultSet: hiring.id)
      ..announceAgentChange();
    await tester.pump();
    expect(beside.thread.tools.shown?.setId, hiring.id);
  });

  testWidgets('leaving for another thread happens in Messages, never in the '
      'second session', (tester) async {
    await start(tester);
    await state.openListed(listed('thread-1'));
    await beside.place(listed('thread-2'));
    var shown = 0;
    state.showThread = () => shown++;
    await beside.openHandoffTarget(
      const BridgeHandoff(
        state: .departed,
        handoffId: 'handoff-1',
        environmentId: fakeEnvironment,
        label: 'Studio',
        threadId: 'thread-1',
      ),
    );
    expect((shown, beside.thread.key.thread), (1, 'thread-2'));
    await beside.delete(listed('thread-2'), worktree: false);
    expect((state.thread.key.thread, shown), ('thread-1', 1));
    await beside.openThread('thread-3', root: acmeRoot);
    expect((state.thread.key.thread, shown), ('thread-3', 2));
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
      selection: .collapsed(offset: 5),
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

  testWidgets('a new connection opens the threads of both sessions', (
    tester,
  ) async {
    await start(tester);
    await state.openListed(listed('thread-1'));
    await beside.place(listed('thread-2'));
    final again = FakeAgentHost()..sessions.addAll(host.sessions);
    await state.addHost(null, again..threadList = host.threadList);
    await tester.pump();
    expect(again.calls, containsAll(['open thread-1', 'open thread-2']));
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

    for (final mode in [
      null,
      BridgePermissions.supervised,
      BridgePermissions.autoAcceptEdits,
      BridgePermissions.auto,
    ]) {
      testWidgets('neither view can raise $mode or continue', (tester) async {
        await start(tester);
        login.mode = mode;
        await placeTwice();
        for (final view in [state, beside]) {
          expect(view.thread.restricted.value, isTrue);
          expect(await view.thread.send('Continue'), isFalse);
          expect(login.mode, mode);
        }
        expect(writes(), isEmpty);
      });
    }

    testWidgets(
      'permissions turned down elsewhere are taken over, not undone',
      (tester) async {
        await start(tester);
        login.mode = .fullAccess;
        await placeTwice();
        login.mode = .supervised;
        expect(await beside.thread.send('Go on'), isFalse);
        expect(await state.thread.send('Go on'), isFalse);
        expect(writes(), isEmpty);
        expect(login.mode, BridgePermissions.supervised);
      },
    );

    testWidgets('a thread of an agent keeps permissions turned down in it', (
      tester,
    ) async {
      await start(tester);
      host.agentList = [
        agentOf('news-bot', thread: 'thread-1', permissions: .fullAccess),
      ];
      await state.agents.load();
      login.mode = .supervised;
      await beside.place(listed('thread-1'));
      expect(await beside.thread.send('Go on'), isFalse);
      expect(writes(), isEmpty);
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
      await other.toggleFavorite(star('one'));
      await shown.toggleFavorite(star('two'));
      expect(host.favoriteList, isEmpty);

      expect(await other.tools.pick(hiring.id), isTrue);
      expect(shown.tools.shown?.setId, hiring.id);

      await other.renameSession('Fix the login');
      expect(shown.sessionTitle.value, 'Fix the login');

      final before = shown.git.value;
      await other.setBranch('main');
      expect(shown.git.value, isNot(same(before)));

      host.agentList = [agentOf('news-bot', thread: 'thread-2')];
      await state.agents.load();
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
      expect(await other.send('@news-bot Any news?'), isTrue);
      expect(shown.mentions.value, hasLength(1));

      await beside.moveThread(listed('thread-1'), '/work/other');
      expect(
        (state.thread.root, beside.thread.root),
        ('/work/other', '/work/other'),
      );
    });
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
    await state.openListed(listed('thread-1'));
    await beside.place(listed('thread-2'));
    final tests = host.sessions['thread-2']!;
    final sides = state.sideChats = _Sides();
    expect(await beside.thread.startSideChat(), isTrue);
    await tester.pump();
    expect(state.open.value.thread, 'thread-2');
    expect(tests.sideChats, hasLength(1));
    expect(login.sideChats, isEmpty);
    expect(sides.opened, [('thread-2', tests.sideChats.single)]);
  });
}

class _Sides() implements SideChats {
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
