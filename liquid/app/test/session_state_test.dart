import 'dart:async';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/chat_settings.dart';
import 'package:liquid/src/session/turn_scope.dart';
import 'package:liquid/src/rust/api/events.dart';
import 'package:liquid/src/rust/api/handoff.dart';
import 'package:liquid/src/rust/api/session.dart';
import 'package:liquid/src/rust/api/thread.dart';
import 'package:liquid/src/rust/api/thread_tools.dart';
import 'package:liquid/src/session/backend.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/session/thread_folders.dart';

import 'fake_backend.dart';

class MovingSession extends FakeSession {
  final moved = FakeGit();

  @override
  Future<void> setBranch(String branch, {String? worktree}) async {
    await super.setBranch(branch, worktree: worktree);
    gitBackend = moved;
  }
}

class DelayedReads extends FakeSession {
  final turnReads = <Completer<List<BridgeTurn>>>[];
  bool gateTurns = false;
  Completer<BridgeSnapshot>? snapshotGate;

  @override
  Future<List<BridgeTurn>> turns() {
    if (!gateTurns) return super.turns();
    final read = Completer<List<BridgeTurn>>();
    turnReads.add(read);
    return read.future;
  }

  @override
  Future<BridgeSnapshot> snapshot() => snapshotGate?.future ?? super.snapshot();
}

class HeldChanges extends FakeSession {
  final holds = <int, Completer<void>>{};

  @override
  Future<List<BridgeFileChange>> turnChanges(
    int from,
    int to, {
    required bool hideWhitespace,
  }) async {
    final files = [fileOf('turn-$from-$to.dart')];
    await holds[from]?.future;
    return files;
  }
}

class UnreadableEvents extends FakeSession {
  UnreadableEvents({super.id});

  @override
  Stream<BridgeEvent> events(int subscription) =>
      throw StateError('the stream is closed');
}

class SlowCancel extends FakeSession {
  SlowCancel({super.id});

  Completer<void>? cancelGate;

  @override
  Stream<BridgeEvent> events(int subscription) =>
      StreamController<BridgeEvent>(onCancel: () => cancelGate?.future).stream;
}

void main() {
  test('the provider catalog follows the set and changes of the open thread, '
      'and Tide has no set', () async {
    const mailOff = BridgeToolChanges(
      skills: [],
      servers: [BridgeToolSwitch(name: 'mail', enabled: false)],
    );
    BridgeThreadTools tools(BridgeThreadSetKind kind, {String? setId}) =>
        BridgeThreadTools(
          kind: kind,
          setId: setId,
          changes: mailOff,
          pending: false,
        );
    Future<(BridgeSetChoice, BridgeToolChanges)> asked(
      BridgeThreadTools? tools, {
      bool builtIn = false,
    }) async {
      final host = FakeAgentHost();
      host.session
        ..tools = tools
        ..chosen = choiceOf('claude-opus-5-5')
        ..isBuiltIn = builtIn;
      final state = SessionState(host);
      addTearDown(state.dispose);
      await pumpEventQueue();
      await state.openThread('thread-1', root: acmeRoot);
      await state.thread.providerCatalog();
      return host.catalogTools.single;
    }

    expect(await asked(tools(BridgeThreadSetKind.oneSet, setId: 's1')), (
      const BridgeSetChoice(kind: BridgeSetChoiceKind.oneSet, id: 's1'),
      mailOff,
    ));
    expect(await asked(tools(BridgeThreadSetKind.custom)), (noSet, mailOff));
    expect(await asked(null), (defaultSet, noToolChanges));
    expect(await asked(null, builtIn: true), (noSet, noToolChanges));
  });

  TestWidgetsFlutterBinding.ensureInitialized();
  late FakeSession session;
  late FakeAgentHost project;
  late SessionState state;

  setUp(() async {
    session = FakeSession();
    project = FakeAgentHost(session: session);
    state = SessionState(project);
    await pumpEventQueue();
  });

  Future<void> open([BridgeSnapshot? snapshot]) async {
    if (snapshot != null) session.current = snapshot;
    await state.openThread('thread-1', root: acmeRoot);
    await pumpEventQueue();
  }

  void expectNotice(String text) => expect(state.notice.value?.text, text);

  Future<void> switchTo(FakeSession next) async {
    project.session = next;
    await state.openThread(next.id, root: acmeRoot);
    await pumpEventQueue();
  }

  BridgeEvent textDelta(int sequence, String text) => event(
    BridgeEventKind.contentDelta,
    sequence,
    item: item(1, BridgeItemKind.assistantMessage),
    text: text,
  );

  BridgeEvent startItem(int sequence, int turn, BridgeItem started) =>
      event(BridgeEventKind.itemStarted, sequence, turn: turn, item: started);

  group('a session', () {
    test('a thread is not shown when its host is removed while its '
        'environment is read', () async {
      final read = Completer<void>();
      project.gates['environmentId'] = read;
      unawaited(state.openThread('thread-1', root: acmeRoot));
      await pumpEventQueue();
      await state.removeHost(null);

      read.complete();
      await pumpEventQueue();
      expect(state.thread.session, isNull);
    });

    test('a question to a host that is not connected does not open its thread '
        'or keep its text', () async {
      expect(
        await state.openThread(
          'thread-2',
          address: 'ws://elsewhere.local:3774',
          root: acmeRoot,
          draft: 'Summarize the feeds.',
        ),
        isFalse,
      );
      expect(project.calls, isNot(contains('open thread-2')));
      expect(state.notice.value?.text, contains('Could not open the thread'));
      await state.openThread('thread-2', root: acmeRoot);
      await pumpEventQueue();
      expect(state.composerDrafts.composer.text, isEmpty);
    });

    test('a question asked while another thread opens does not open that '
        'thread late or put its text in the open composer', () async {
      final read = Completer<void>();
      project.hold = read;
      final asked = state.openThread(
        'thread-2',
        root: acmeRoot,
        draft: 'Summarize the feeds.',
      );
      await pumpEventQueue();
      project.hold = null;
      project.session = FakeSession(id: 'thread-3');
      await state.openThread('thread-3', root: acmeRoot);
      read.complete();
      expect(await asked, isFalse);
      await pumpEventQueue();
      expect(state.open.value.thread, 'thread-3');
      expect(state.composerDrafts.composer.text, isEmpty);
    });

    test('a title renamed while another thread opens stays with the thread it '
        'was renamed in', () async {
      await open();
      final renaming = Completer<void>();
      project.gates['rename'] = renaming;
      unawaited(state.thread.renameSession('Renamed'));
      await pumpEventQueue();
      project.session = FakeSession(id: 'thread-2')..sessionTitle = 'Ops';
      await state.openThread('thread-2', root: acmeRoot);
      await pumpEventQueue();
      renaming.complete();
      await pumpEventQueue();
      expect(state.open.value.thread, 'thread-2');
      expect(state.thread.sessionTitle.value, 'Ops');
    });

    test('a thread that fails to subscribe reports the error and stays '
        'selected and empty', () async {
      await open();
      project.session.failures['subscribe'] = StateError('the host is busy');
      expect(
        await state.openThread(
          'thread-2',
          root: acmeRoot,
          draft: 'Summarize the feeds.',
        ),
        isFalse,
      );

      await pumpEventQueue();
      expect(state.notice.value?.text, contains('the host is busy'));
      expect(state.open.value.thread, 'thread-2');
      expect(state.thread.session, isNull);
    });

    test('a thread whose models cannot be read still opens and reports the '
        'error', () async {
      project.failures['providers'] = StateError('the host is busy');
      await state.openThread('thread-2', root: acmeRoot);
      await pumpEventQueue();

      expect(state.notice.value?.text, contains('Could not read the models'));
      expect(state.thread.session?.id, 'thread-2');
    });

    test('a thread whose title cannot be read reports the error and stays '
        'selected', () async {
      await open();
      project.session.failures['title'] = StateError('the host is busy');
      expect(
        await state.openThread(
          'thread-2',
          root: acmeRoot,
          draft: 'Summarize the feeds.',
        ),
        isFalse,
      );

      await pumpEventQueue();
      expect(state.notice.value?.text, contains('the host is busy'));
      expect(state.open.value.thread, 'thread-2');
      expect(state.thread.session, isNull);
    });

    test('a follow-up sent while a new thread attaches does not start another '
        'thread', () async {
      await state.loadStart();
      state.chooseStartRoot(acmeRoot);
      await pumpEventQueue();
      final subscribe = Completer<void>();
      project.session.gates['subscribe'] = subscribe;
      final first = state.thread.send('Plan the release.');
      await pumpEventQueue();

      expect(await state.thread.send('Follow up.'), isFalse);
      subscribe.complete();

      expect(await first, isTrue);
      await pumpEventQueue();
      expect(
        project.calls.where((call) => call.startsWith('start ')),
        hasLength(1),
      );
      expect(state.open.value.thread, project.startThreads.single);
    });

    test('a new thread starts under a thread id the app generates', () async {
      await state.loadStart();
      state.chooseStartRoot(acmeRoot);
      await pumpEventQueue();

      expect(await state.thread.send('Plan the release.'), isTrue);

      expect(
        project.startThreads.single,
        matches(RegExp(r'^thread-[0-9a-f]{24}$')),
      );
    });

    test('a new thread is open under the id it starts with, from the click '
        'on', () async {
      await state.loadStart();
      state.newSession();
      state.chooseStartRoot(acmeRoot);
      await pumpEventQueue();
      final id = state.open.value.thread;
      expect(id, matches(RegExp(r'^thread-[0-9a-f]{24}$')));

      expect(await state.thread.send('Plan the release.'), isTrue);

      expect(project.startThreads.single, id);
      expect(state.open.value.thread, id);
    });

    test('New thread reuses the unsent draft of the same start target, with '
        'its text and settings', () async {
      await state.loadStart();
      state.chooseStartRoot(acmeRoot);
      await pumpEventQueue();
      final draft = state.open.value;
      state.composerDrafts.replace('Plan the release.');
      await state.thread.setPermissions(BridgePermissions.auto);

      state.newSession(start: (address: null, root: acmeRoot));

      expect(state.open.value, draft);
      expect(state.composerDrafts.composer.text, 'Plan the release.');
      expect(state.thread.permissions.value, BridgePermissions.auto);
    });

    test('New thread for another start target opens a new draft and keeps the '
        'first draft’s text', () async {
      await state.loadStart();
      state.chooseStartRoot(acmeRoot);
      await pumpEventQueue();
      final draft = state.open.value;
      state.composerDrafts.replace('Plan the release.');

      state.newSession(start: (address: null, root: null));

      expect(state.open.value, isNot(draft));
      expect(state.composerDrafts.composer.text, isEmpty);
      expect(state.thread.permissions.value, BridgePermissions.supervised);
      state.newSession(start: (address: null, root: acmeRoot));
      expect(state.open.value, draft);
      expect(state.composerDrafts.composer.text, 'Plan the release.');
    });

    test('a retry after the start fails opens the thread it started instead of '
        'starting another', () async {
      await state.loadStart();
      state.newSession();
      state.chooseStartRoot(acmeRoot);
      await pumpEventQueue();
      final id = state.open.value.thread;
      project.openError = StateError('the host is busy');
      expect(await state.thread.send('Plan the release.'), isFalse);
      project.openError = null;
      project.threadList = [threadOf(id)];

      expect(await state.thread.send('Plan the release.'), isFalse);

      expect(
        project.calls.where((call) => call.startsWith('start ')),
        hasLength(1),
      );
      expect(state.open.value.thread, id);
      expect(state.thread.session, isNotNull);
    });

    test('a retry after a start the host never recorded starts the thread '
        'again under the same id', () async {
      await state.loadStart();
      state.newSession();
      state.chooseStartRoot(acmeRoot);
      await pumpEventQueue();
      final id = state.open.value.thread;
      project.openError = StateError('the host is busy');
      expect(await state.thread.send('Plan the release.'), isFalse);
      project.openError = null;

      expect(await state.thread.send('Plan the release.'), isTrue);

      expect(project.startThreads, [id, id]);
      expect(state.open.value.thread, id);
      expect(state.thread.session, isNotNull);
    });

    test('a new thread whose start fails removes the empty folder it created, '
        'and its retry starts in a new folder', () async {
      final threads = Directory.systemTemp.createTempSync('liquid-threads-');
      addTearDown(() => threads.deleteSync(recursive: true));
      state = SessionState(project, folders: ThreadFolders(threads.path));
      await state.loadStart();
      project.openError = StateError('the host is busy');

      expect(await state.thread.send('Plan the release.'), isFalse);
      expect(state.notice.value?.text, contains('the host is busy'));
      expect(threads.listSync(), isEmpty);
      project.openError = null;

      expect(await state.thread.send('Plan the release.'), isTrue);
      expect(Directory(project.startRoots.last).existsSync(), isTrue);
    });

    test('a new thread switched away from while its folder is made starts '
        'without holding its session open', () async {
      final threads = Directory.systemTemp.createTempSync('liquid-threads-');
      addTearDown(() => threads.deleteSync(recursive: true));
      state = SessionState(project, folders: ThreadFolders(threads.path));
      await state.loadStart();
      final started = state.thread.send('Plan the release.');
      project.sessions['thread-2'] = FakeSession(id: 'thread-2');
      await state.openThread('thread-2', root: acmeRoot);
      await started;

      expect(project.startThreads, hasLength(1));
      expect(session.closed, isTrue);
      expect(state.open.value.thread, 'thread-2');
    });

    test('a draft left while its start fails starts and opens when New '
        'thread returns to it', () async {
      await state.loadStart();
      state.chooseStartRoot(acmeRoot);
      await pumpEventQueue();
      final id = state.open.value.thread;
      final starting = Completer<void>();
      project.gates['start'] = starting;
      project.failures['start'] = StateError('the host is busy');
      final first = state.thread.send('Plan the release.');
      await pumpEventQueue();
      project.sessions['thread-2'] = FakeSession(id: 'thread-2');
      await state.openThread('thread-2', root: acmeRoot);
      starting.complete();
      expect(await first, isFalse);

      state.newSession(start: (address: null, root: acmeRoot));
      expect(state.open.value.thread, id);
      expect(await state.thread.send('Plan the release.'), isTrue);
      expect(state.thread.session?.id, id);
    });

    test('a retry after a failed start with no project starts in the project '
        'chosen since, and drops the folder the failed start kept', () async {
      final threads = Directory.systemTemp.createTempSync('liquid-threads-');
      addTearDown(() => threads.deleteSync(recursive: true));
      state = SessionState(project, folders: ThreadFolders(threads.path));
      await state.loadStart();
      project.openError = StateError('the host is busy');
      project.failures['threads'] = StateError('the host is unreachable');
      expect(await state.thread.send('Plan the release.'), isFalse);
      expect(threads.listSync(), isEmpty);
      project.openError = null;
      state.chooseStartRoot(acmeRoot);
      await pumpEventQueue();

      expect(await state.thread.send('Plan the release.'), isTrue);

      expect(project.startRoots.last, acmeRoot);
    });

    test('a retry after a failed start in a project starts in the project '
        'chosen since', () async {
      await state.loadStart();
      state.chooseStartRoot(acmeRoot);
      await pumpEventQueue();
      project.openError = StateError('the host is busy');
      expect(await state.thread.send('Plan the release.'), isFalse);
      project.openError = null;
      state.chooseStartRoot('/work/beta-web');
      await pumpEventQueue();

      expect(await state.thread.send('Plan the release.'), isTrue);

      expect(project.startRoots.last, '/work/beta-web');
    });

    test('New chat after a Tide start fails opens a fresh draft', () async {
      await state.loadStart();
      state.newSession(builtIn: true, start: (address: null, root: acmeRoot));
      await pumpEventQueue();
      final asked = state.open.value.thread;
      project.openError = StateError('the host is busy');
      expect(await state.thread.send('Summarize the feeds.'), isFalse);
      project.openError = null;

      state.newSession(start: (address: null, root: acmeRoot));

      expect(state.open.value.thread, isNot(asked));
    });

    test('a reopened thread shows the permissions it runs with', () async {
      session.mode = BridgePermissions.fullAccess;
      await open();

      expect(state.thread.permissions.value, BridgePermissions.fullAccess);
    });

    test('leaving a thread stops following its checkout', () async {
      await open();
      project.sessions['thread-2'] = FakeSession(id: 'thread-2');
      await state.openThread('thread-2', root: acmeRoot);

      expect(session.gitBackend.closed, isTrue);
    });

    test('a fork that finishes after its thread is left is not '
        'opened', () async {
      await open();
      final forking = Completer<void>();
      session.gates['fork'] = forking;
      final fork = state.thread.fork(1);
      await pumpEventQueue();
      project.sessions['thread-2'] = FakeSession(id: 'thread-2');
      await state.openThread('thread-2', root: acmeRoot);

      forking.complete();
      await fork;
      await pumpEventQueue();

      expect(project.calls, isNot(contains('open ${session.forks.single}')));
      expect(state.open.value.thread, 'thread-2');
    });

    test('a fork of a thread with no session reports the failure', () async {
      await state.loadStart();

      await state.thread.fork(1);

      expect(
        state.notice.value?.text,
        contains('Failed to fork this response'),
      );
    });

    test(
      'a new thread without a project needs a folder store to start',
      () async {
        await state.loadStart();

        expect(await state.thread.send('Plan the release.'), isFalse);
        expect(
          state.notice.value?.text,
          contains('no folder for a thread without a project'),
        );
        expect(
          project.calls.where((call) => call.startsWith('start ')),
          isEmpty,
        );
      },
    );

    test('a thread whose events cannot be subscribed reports the error and '
        'stays selected and empty', () async {
      project.session = UnreadableEvents(id: 'thread-2');
      await state.openThread('thread-2', root: acmeRoot);
      await pumpEventQueue();

      expect(state.notice.value?.text, contains('the stream is closed'));
      expect(state.open.value.thread, 'thread-2');
      expect(state.thread.session, isNull);
    });

    test('a question that switched threads is not undone while the previous '
        'thread is still closing', () async {
      final previous = SlowCancel();
      await switchTo(previous);
      previous.cancelGate = Completer<void>();
      final asked = state.openThread(
        'thread-2',
        root: acmeRoot,
        draft: 'Summarize the feeds.',
      );
      await pumpEventQueue();
      previous.cancelGate!.complete();

      expect(await asked, isTrue);
      await pumpEventQueue();
      expect(state.open.value.thread, 'thread-2');
      expect(state.composerDrafts.composer.text, 'Summarize the feeds.');
    });

    test('a slower turn read cannot replace a newer one', () async {
      final delayed = DelayedReads();
      await switchTo(delayed);
      delayed.gateTurns = true;
      delayed.emit(event(BridgeEventKind.turnStarted, 1, turn: 1));
      delayed.emit(event(BridgeEventKind.turnCompleted, 2, turn: 1));
      await pumpEventQueue();

      delayed.turnReads[1].complete([turnOf(1)]);
      await pumpEventQueue();
      delayed.turnReads[0].complete([
        turnOf(1, status: BridgeTurnStatus.running, checkpoint: false),
      ]);
      await pumpEventQueue();

      expect(state.thread.status.value, RunStatus.idle);
    });

    test(
      'events received during a snapshot recovery survive its restore',
      () async {
        final delayed = DelayedReads()
          ..snapshotGate = Completer<BridgeSnapshot>();
        await switchTo(delayed);
        delayed.emit(event(BridgeEventKind.fellBehind, 1));
        await pumpEventQueue();

        delayed.emit(startItem(2, 1, item(1, BridgeItemKind.assistantMessage)));
        delayed.emit(textDelta(3, 'newer'));
        delayed.emit(
          event(BridgeEventKind.requestOpened, 4, request: approvalOf('a1')),
        );
        await pumpEventQueue();
        delayed.snapshotGate!.complete(snapshotOf(sequence: 1));
        await pumpEventQueue();

        expect(
          (
            state.thread.items.value.single.text.value,
            state.thread.request.value?.id,
          ),
          ('newer', 'a1'),
        );
      },
    );

    test(
      'a content delta does not republish unchanged pending requests',
      () async {
        await open();
        session.emit(startItem(1, 1, item(1, BridgeItemKind.assistantMessage)));
        session.emit(
          event(BridgeEventKind.requestOpened, 2, request: approvalOf('a1')),
        );
        await pumpEventQueue();
        var published = 0;
        state.thread.requests.addListener(() => published++);

        session.emit(textDelta(3, 'streaming'));
        await pumpEventQueue();
        expect(published, 0);

        session.emit(
          event(BridgeEventKind.requestResolved, 4, requestId: 'a1'),
        );
        await pumpEventQueue();
        expect(published, 1);
      },
    );

    test('a snapshot restore republishes the pending requests', () async {
      session.current = snapshotOf(requests: [approvalOf('a1')]);
      await open();
      var published = 0;
      state.thread.requests.addListener(() => published++);

      session.emit(event(BridgeEventKind.fellBehind, 1));
      await pumpEventQueue();
      expect(published, 1);
      expect(state.thread.requests.value.single.id, 'a1');
    });

    test(
      'an agent change received during a snapshot recovery is still read',
      () async {
        project.agentList = [agentOf('news-bot', thread: 'thread-1')];
        final delayed = DelayedReads()
          ..snapshotGate = Completer<BridgeSnapshot>();
        await switchTo(delayed);
        expect(state.agents.list.value.single.agent.title, 'news-bot');

        project.agentList = [
          agentOf('news-bot', title: 'Avalon', thread: 'thread-1'),
        ];
        delayed.emit(event(BridgeEventKind.fellBehind, 1));
        await pumpEventQueue();
        delayed.emit(event(BridgeEventKind.agentChanged, 0));
        await pumpEventQueue();
        delayed.snapshotGate!.complete(snapshotOf(sequence: 1));
        await pumpEventQueue();

        expect(state.agents.list.value.single.agent.title, 'Avalon');
      },
    );

    test(
      'a rename missed during a stream gap is read after the snapshot recovery',
      () async {
        project.agentList = [agentOf('news-bot', thread: 'thread-1')];
        session.sessionTitle = 'Old name';
        await open();
        expect(state.thread.sessionTitle.value, 'Old name');

        project.agentList = [
          agentOf('news-bot', title: 'Avalon', thread: 'thread-1'),
        ];
        session.sessionTitle = 'New name';
        session.emit(event(BridgeEventKind.fellBehind, 1));
        await pumpEventQueue();

        expect(state.thread.sessionTitle.value, 'New name');
        expect(state.agents.list.value.single.agent.title, 'Avalon');
      },
    );

    test('a refused model change keeps the old one', () async {
      session.chosen = choiceOf('claude-haiku');
      await open();
      session.modelError = 'the model is gone';
      await state.thread.setModel(choiceOf('claude-opus-5-5'));
      expect(state.thread.model.value, choiceOf('claude-haiku'));
      expectNotice('Could not apply the model selection: the model is gone');
    });

    test('a model pick shows at once, and the next pick and message build on '
        'it', () async {
      session.chosen = choiceOf('claude-haiku');
      await open();
      final gate = session.gates['setModel'] = Completer<void>();
      final first = state.thread.setModel(choiceOf('claude-opus-5-5'));
      expect(state.thread.model.value, choiceOf('claude-opus-5-5'));

      final second = state.thread.setModel(choiceOf('gpt-6.2-sol'));
      final sent = state.thread.send('Go on.');
      await pumpEventQueue();
      expect(session.calls, isNot(contains('send Go on.')));

      gate.complete();
      await Future.wait([first, second]);
      expect(await sent, isTrue);
      expect(
        session.calls.where(
          (call) => call.startsWith('model ') || call.startsWith('send '),
        ),
        ['model claude-opus-5-5', 'model gpt-6.2-sol', 'send Go on.'],
      );
    });

    test('two refused model picks return to the model in effect and keep a '
        'waiting message back', () async {
      session.chosen = choiceOf('claude-haiku');
      await open();
      session.modelError = 'the model is gone';
      final gate = session.gates['setModel'] = Completer<void>();
      final picks = [
        state.thread.setModel(choiceOf('claude-opus-5-5')),
        state.thread.setModel(choiceOf('gpt-6.2-sol')),
      ];
      final sent = state.thread.send('Go on.');
      gate.complete();
      await Future.wait(picks);
      expect(state.thread.model.value, choiceOf('claude-haiku'));
      expect(await sent, isFalse);
      expect(session.calls, isNot(contains('send Go on.')));
    });

    test('a permission change applies with the next message, as in T3, and '
        'a refused change sends nothing', () async {
      session.mode = BridgePermissions.supervised;
      await open();

      await state.thread.setPermissions(BridgePermissions.fullAccess);

      expect(state.thread.permissions.value, BridgePermissions.fullAccess);
      expect(session.calls, isNot(contains('permissions fullAccess')));

      session.permissionsError = 'the agent is busy';
      expect(await state.thread.send('Go on.', steer: true), isFalse);
      expectNotice('Could not change the permissions: the agent is busy');
      expect(session.calls, isNot(contains('steer Go on.')));

      session.permissionsError = null;
      expect(await state.thread.send('Go on.', steer: true), isTrue);
      expect(session.calls.sublist(session.calls.length - 2), [
        'permissions fullAccess',
        'steer Go on.',
      ]);
      expect(state.thread.permissions.value, BridgePermissions.fullAccess);
    });

    test('a pending permission change survives switching threads and is '
        'sent with the next message', () async {
      session.mode = BridgePermissions.supervised;
      await open();
      await state.thread.setPermissions(BridgePermissions.fullAccess);

      project.sessions['thread-2'] = FakeSession(id: 'thread-2');
      await state.openThread('thread-2', root: acmeRoot);
      await pumpEventQueue();
      await state.openThread('thread-1', root: acmeRoot);
      await pumpEventQueue();

      expect(state.thread.permissions.value, BridgePermissions.fullAccess);
      expect(session.calls, isNot(contains('permissions fullAccess')));
      expect(await state.thread.send('Go on.'), isTrue);
      expect(session.calls.sublist(session.calls.length - 2), [
        'permissions fullAccess',
        'send Go on.',
      ]);
    });
  });

  group('a secret request', () {
    test(
      'waits for the person apart from the approvals and questions',
      () async {
        await open(snapshotOf(requests: [approvalOf('a1'), secretOf('s1')]));
        expect(
          (
            state.thread.request.value?.id,
            state.thread.requests.value.map((r) => r.id).join(),
            state.thread.secretRequest.value?.id,
            state.thread.status.value,
          ),
          ('a1', 'a1', 's1', RunStatus.waitingForYou),
        );

        session.emit(
          event(BridgeEventKind.requestResolved, 2, requestId: 'a1'),
        );
        await pumpEventQueue();
        expect(
          (state.thread.request.value, state.thread.status.value),
          (null, RunStatus.waitingForYou),
        );

        session.emit(
          event(BridgeEventKind.requestResolved, 3, requestId: 's1'),
        );
        await pumpEventQueue();
        expect(
          (state.thread.secretRequest.value, state.thread.status.value),
          (null, RunStatus.idle),
        );

        session.emit(
          event(BridgeEventKind.requestOpened, 4, request: secretOf('s2')),
        );
        await pumpEventQueue();
        expect(
          (
            state.thread.secretRequest.value?.id,
            state.thread.requests.value.length,
          ),
          ('s2', 0),
        );
      },
    );
  });

  group('the composer permission', () {
    test('the first composer starts with the saved permission setting', () {
      final fresh = SessionState(
        project,
        chatSettings: ChatSettingsController(
          const ChatSettings(newThreadPermissions: BridgePermissions.auto),
        ),
      );
      expect(fresh.thread.permissions.value, BridgePermissions.auto);
    });

    test('an unrelated Chat setting keeps the composer choice, and a change '
        'to the permission setting applies it', () async {
      final chat = ChatSettingsController(
        const ChatSettings(newThreadPermissions: BridgePermissions.fullAccess),
      );
      final composer = SessionState(project, chatSettings: chat);
      await composer.thread.setPermissions(BridgePermissions.supervised);

      chat.value = chat.value.copyWith(toolCalls: ToolCallVisibility.hideAll);
      expect(composer.thread.permissions.value, BridgePermissions.supervised);

      chat.value = chat.value.copyWith(
        newThreadPermissions: () => BridgePermissions.auto,
      );
      expect(composer.thread.permissions.value, BridgePermissions.auto);
    });
  });

  group('the composer model', () {
    Future<SessionState> composerWith(ChatSettingsController chat) async {
      project.providerList = [
        providerOf(
          models: [
            modelOf('claude-opus-5-5', 'Claude Opus 5.5'),
            modelOf('claude-haiku', 'Claude Haiku'),
            modelOf('claude-sonnet', 'Claude Sonnet'),
          ],
        ),
      ];
      final composer = SessionState(project, chatSettings: chat);
      await composer.loadStart();
      return composer;
    }

    test('an unrelated Chat setting keeps the composer choice, and a change '
        'to the model setting applies it', () async {
      final chat = ChatSettingsController(
        ChatSettings(newThreadModel: choiceOf('claude-haiku')),
      );
      final composer = await composerWith(chat);
      await composer.thread.setModel(choiceOf('claude-opus-5-5'));

      chat.value = chat.value.copyWith(toolCalls: ToolCallVisibility.hideAll);
      expect(composer.thread.model.value, choiceOf('claude-opus-5-5'));

      chat.value = chat.value.copyWith(
        newThreadModel: () => choiceOf('claude-sonnet'),
      );
      expect(composer.thread.model.value, choiceOf('claude-sonnet'));
    });

    test('clearing the model setting recomputes the host default at once, '
        'and the next thread starts with it', () async {
      final chat = ChatSettingsController(
        ChatSettings(newThreadModel: choiceOf('claude-haiku')),
      );
      final composer = await composerWith(chat);

      chat.value = chat.value.copyWith(newThreadModel: () => null);
      expect(composer.thread.model.value, choiceOf('claude-opus-5-5'));

      composer.newSession();
      expect(composer.thread.model.value, choiceOf('claude-opus-5-5'));
    });

    test('a saved model is applied only while an available provider still '
        'offers it; otherwise the host default is', () async {
      final cases = <(List<BridgeProvider>, BridgeModelChoice)>[
        (
          [
            providerOf(models: [modelOf('claude-opus-5-5', 'Claude Opus 5.5')]),
          ],
          choiceOf('claude-opus-5-5'),
        ),
        (
          [
            BridgeProvider(
              instance: 'claudeAgent',
              driver: 'claudeAgent',
              name: 'Claude',
              available: false,
              models: [modelOf('claude-haiku', 'Claude Haiku')],
            ),
            BridgeProvider(
              instance: 'other',
              driver: 'other',
              name: 'Other',
              available: true,
              models: [modelOf('other-model', 'Other model')],
            ),
          ],
          const BridgeModelChoice(
            instance: 'other',
            model: 'other-model',
            optionIds: [],
            values: [],
          ),
        ),
      ];
      for (final (providers, expected) in cases) {
        project.providerList = providers;
        final composer = SessionState(
          project,
          chatSettings: ChatSettingsController(
            ChatSettings(newThreadModel: choiceOf('claude-haiku')),
          ),
        );
        await composer.loadStart();
        expect(composer.thread.model.value, expected);
      }
    });
  });

  group('a citation source', () {
    test('opens on the agent host that its citation recorded', () async {
      final studioSession = FakeSession(id: 'studio-thread');
      final studio = FakeAgentHost(session: studioSession)
        ..environment = 'studio-env'
        ..threadList = [threadOf('studio-thread', title: 'Studio work')];
      await state.addHost('ws://studio.local:3774', studio);
      await open();

      await state.openSource('studio-thread', environment: 'studio-env');
      await pumpEventQueue();

      expect(studio.calls, contains('open studio-thread'));
      expect(state.thread.session, same(studioSession));
    });

    test(
      'a citation skips a host whose environment lookup fails or differs',
      () async {
        final reconnecting = FakeAgentHost(session: FakeSession(id: 'other'))
          ..environment = 'studio-env'
          ..failures['environmentId'] = StateError('reconnecting');
        final elsewhere =
            FakeAgentHost(session: FakeSession(id: 'studio-thread'))
              ..environment = 'other-env'
              ..threadList = [threadOf('studio-thread', title: 'Elsewhere')];
        final studioSession = FakeSession(id: 'studio-thread');
        final studio = FakeAgentHost(session: studioSession)
          ..environment = 'studio-env'
          ..threadList = [threadOf('studio-thread', title: 'Studio work')];
        await expectLater(
          state.addHost('ws://reconnecting.local:3774', reconnecting),
          throwsA(isA<StateError>()),
        );
        await state.addHost('ws://elsewhere.local:3774', elsewhere);
        await state.addHost('ws://studio.local:3774', studio);
        await open();

        await state.openSource('studio-thread', environment: 'studio-env');
        await pumpEventQueue();

        expect(state.thread.session, same(studioSession));
      },
    );

    test('a citation skips a host whose thread lookup fails', () async {
      final broken = FakeAgentHost(session: FakeSession(id: 'other'))
        ..environment = 'studio-env';
      final studioSession = FakeSession(id: 'studio-thread');
      final studio = FakeAgentHost(session: studioSession)
        ..environment = 'studio-env'
        ..threadList = [threadOf('studio-thread', title: 'Studio work')];
      await state.addHost('ws://broken.local:3774', broken);
      await state.addHost('ws://studio.local:3774', studio);
      await open();
      broken.failures['threads'] = StateError('reconnecting');

      await state.openSource('studio-thread', environment: 'studio-env');
      await pumpEventQueue();

      expect(state.thread.session, same(studioSession));
      expect(state.notice.value, isNull);
    });

    test('a citation of the open thread id from another environment opens its '
        'own thread', () async {
      project
        ..environment = 'other-env'
        ..session = FakeSession(id: 'studio-thread');
      await state.openThread('studio-thread', root: acmeRoot);
      await pumpEventQueue();
      final studioSession = FakeSession(id: 'studio-thread');
      final studio = FakeAgentHost(session: studioSession)
        ..environment = 'studio-env'
        ..threadList = [threadOf('studio-thread', title: 'Studio work')];
      await state.addHost('ws://studio.local:3774', studio);

      await state.openSource('studio-thread', environment: 'studio-env');
      await pumpEventQueue();

      expect(state.thread.session, same(studioSession));
    });

    test('a citation whose thread lookup finishes after a newer selection '
        'does not take over', () async {
      final studio = FakeAgentHost(session: FakeSession(id: 'studio-thread'))
        ..environment = 'studio-env'
        ..threadList = [threadOf('studio-thread', title: 'Studio work')];
      await state.addHost('ws://studio.local:3774', studio);
      await open();
      final lookup = Completer<void>();
      studio.gates['threads'] = lookup;

      final cited = state.openSource(
        'studio-thread',
        environment: 'studio-env',
      );
      await pumpEventQueue();
      await switchTo(FakeSession(id: 'thread-2'));
      lookup.complete();
      await cited;
      await pumpEventQueue();

      expect(state.thread.session?.id, 'thread-2');
    });
  });

  group('the status notices and favorite models', () {
    test('clearing the notices empties the status bar at once', () async {
      await state.loadStart();
      state.notify(NoticeLevel.error, 'first');
      state.notify(NoticeLevel.warning, 'second');

      state.clearNotices();

      expect(state.notice.value, isNull);
      expect(state.notices.value, isEmpty);
    });

    test('starring a model saves it on the host, and starring it again '
        'removes it', () async {
      await open();
      const opus = BridgeModelFavorite(
        provider: 'anthropic',
        model: 'claude-opus-5-5',
      );

      await state.toggleFavorite(opus);
      expect(project.favoriteList, [opus]);

      await state.toggleFavorite(opus);
      expect(state.thread.favorites.value, isEmpty);
      expect(project.favoriteList, isEmpty);
    });
  });

  group('a thread that is archived or deleted', () {
    BridgePreviewAnnotation annotation() => BridgePreviewAnnotation(
      pageUrl: 'https://example.com',
      pageTitle: null,
      comment: 'Make this larger.',
      elements: const [],
      regionCount: 0,
      strokeCount: 0,
      styleChanges: const [],
    );

    test('drops the Browser annotations it has not sent', () async {
      await open();
      state.annotate(annotation(), send: false);
      await state.archive('thread-1', root: acmeRoot, archived: true);
      expect(state.annotations.value, isEmpty);
    });

    test('forgets the Browser annotations it has not sent', () async {
      await open();
      state.annotate(annotation(), send: false);
      await state.delete('thread-1', worktree: false, root: acmeRoot);
      await state.openThread('thread-1', root: acmeRoot);
      await pumpEventQueue();
      expect(state.annotations.value, isEmpty);
    });
  });

  group('a handoff', () {
    test('the thread it moved opens on the click and fills when its host '
        'answers', () async {
      final studio = FakeAgentHost(session: FakeSession(id: 'thread-9'))
        ..environment = 'studio-env'
        ..threadList = [threadOf('thread-9', title: 'Plans')];
      final bare = SessionState(null)..openHost = (_) async => studio;
      addTearDown(bare.dispose);
      await bare.addHost('ws://studio.local:3774', studio);
      final listing = Completer<void>();
      studio.gates['threads'] = listing;

      final opening = bare.openHandoffTarget(
        const BridgeHandoff(
          state: BridgeHandoffState.departed,
          handoffId: 'handoff-1',
          environmentId: 'studio-env',
          label: 'Studio',
          threadId: 'thread-9',
        ),
      );
      await pumpEventQueue();

      expect(bare.open.value, (environment: 'studio-env', thread: 'thread-9'));
      listing.complete();
      await opening;
      await pumpEventQueue();

      expect(studio.calls, contains('open thread-9'));
      expect(bare.thread.session, isNotNull);
      expect(bare.open.value.thread, 'thread-9');
    });
  });

  group('the Diff panel', () {
    test('the Uncommitted scope re-reads when the status changes', () async {
      await open();
      session.gitBackend.changes = [fileOf('a.dart')];
      await state.thread.showTurns(const UncommittedChanges());
      expect(state.thread.diff.changed.value?.map((file) => file.path), [
        'a.dart',
      ]);

      session.gitBackend.changes = [fileOf('a.dart'), fileOf('b.dart')];
      session.gitBackend.change(gitStatusOf(changes: [fileOf('b.dart')]));
      await pumpEventQueue();

      expect(state.thread.diff.changed.value?.map((file) => file.path), [
        'a.dart',
        'b.dart',
      ]);
      session.gitBackend.patches['a.dart'] = '+uncommitted';
      expect(await state.thread.patch('a.dart'), '+uncommitted');
    });
  });
}
