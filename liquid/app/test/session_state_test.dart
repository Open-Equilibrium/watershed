import 'dart:async';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/chat_settings.dart';
import 'package:liquid/src/rust/api/events.dart';
import 'package:liquid/src/rust/api/handoff.dart';
import 'package:liquid/src/rust/api/session.dart';
import 'package:liquid/src/rust/api/thread.dart';
import 'package:liquid/src/rust/api/thread_tools.dart';
import 'package:liquid/src/session/backend.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/session/thread_folders.dart';
import 'package:liquid/src/session/turn_scope.dart';

import 'fake_backend.dart';

const _prompt = 'Plan the release.';
const _feeds = 'Summarize the feeds.';
final _haiku = choiceOf('claude-haiku');
final _opus = choiceOf('claude-opus-5-5');

class _DelayedReads() extends FakeSession {
  Completer<BridgeSnapshot>? snapshotGate;
  int snapshots = 0;

  @override
  Future<BridgeSnapshot> snapshot() {
    snapshots++;
    return snapshotGate?.future ?? super.snapshot();
  }
}

class _UnreadableEvents({super.id}) extends FakeSession {
  @override
  Stream<BridgeEvent> events(int subscription) =>
      throw StateError('the host is busy');
}

class _SlowCancel() extends FakeSession {
  final cancelled = Completer<void>();

  @override
  Stream<BridgeEvent> events(int subscription) =>
      StreamController<BridgeEvent>(onCancel: () => cancelled.future).stream;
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

    expect(await asked(tools(.oneSet, setId: 's1')), (
      const BridgeSetChoice(kind: .oneSet, id: 's1'),
      mailOff,
    ));
    expect(await asked(tools(.custom)), (noSet, mailOff));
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

  Future<bool> ask(String id, {String? address}) =>
      state.openThread(id, address: address, root: acmeRoot, draft: _feeds);

  Future<void> switchTo(FakeSession next) async {
    project.session = next;
    await state.openThread(next.id, root: acmeRoot);
    await pumpEventQueue();
  }

  Future<void> open() => switchTo(session);

  Future<void> leave() => switchTo(FakeSession(id: 'thread-2'));

  Future<String> openDraft([String? root = acmeRoot]) async {
    await state.loadStart();
    state.newSession();
    if (root != null) state.chooseStartRoot(root);
    await pumpEventQueue();
    return state.open.value.thread;
  }

  Directory useFolders() {
    final threads = Directory.systemTemp.createTempSync('liquid-threads-');
    addTearDown(() => threads.deleteSync(recursive: true));
    state = SessionState(project, folders: ThreadFolders(threads.path));
    return threads;
  }

  Future<void> failStart() async {
    project.openError = StateError('the host is busy');
    expect(await state.thread.send(_prompt), isFalse);
    expect(state.notice.value?.text, contains('the host is busy'));
    project.openError = null;
  }

  Future<void> emit(BridgeEvent event) {
    project.session.emit(event);
    return pumpEventQueue();
  }

  BridgeEvent requestOpened(int sequence, BridgeRequest request) =>
      event(.requestOpened, sequence, request: request);

  BridgeEvent requestResolved(int sequence, String id) =>
      event(.requestResolved, sequence, requestId: id);

  BridgeEvent replyStarted(int sequence) =>
      event(.itemStarted, sequence, turn: 1, item: item(1, .assistantMessage));

  BridgeEvent textDelta(int sequence, String text, {int of = 1}) => event(
    .contentDelta,
    sequence,
    item: item(of, .assistantMessage),
    text: text,
  );

  group('opening a thread', () {
    test(
      'ends when its host is removed while its environment is read',
      () async {
        final read = project.gates['environmentId'] = Completer<void>();
        unawaited(state.openThread('thread-1', root: acmeRoot));
        await pumpEventQueue();
        await state.removeHost(null);
        read.complete();
        await pumpEventQueue();
        expect(state.thread.session, isNull);
      },
    );

    test(
      'on a host that is not connected opens nothing and keeps no text',
      () async {
        expect(await ask('thread-2', address: 'ws://elsewhere:3774'), isFalse);
        expect(project.calls, isNot(contains('open thread-2')));
        expect(state.notice.value?.text, contains('Could not open the thread'));
        await leave();
        expect(state.composerDrafts.composer.text, isEmpty);
      },
    );

    test('that is overtaken never opens late, nor puts its question in the '
        'open composer', () async {
      final read = project.hold = Completer<void>();
      final asked = ask('thread-2');
      await pumpEventQueue();
      project.hold = null;
      await switchTo(FakeSession(id: 'thread-3'));
      read.complete();
      expect(await asked, isFalse);
      await pumpEventQueue();
      expect(state.open.value.thread, 'thread-3');
      expect(state.composerDrafts.composer.text, isEmpty);
    });

    test('is not undone while the previous thread is still closing', () async {
      final previous = _SlowCancel();
      await switchTo(previous);
      final asked = ask('thread-2');
      await pumpEventQueue();
      previous.cancelled.complete();
      expect(await asked, isTrue);
      await pumpEventQueue();
      expect(state.open.value.thread, 'thread-2');
      expect(state.composerDrafts.composer.text, _feeds);
    });

    test('that fails to subscribe or to read its title or events reports the '
        'error and stays selected and empty', () async {
      for (final failing in [
        FakeSession(id: 'thread-2')
          ..failures['subscribe'] = StateError('the host is busy'),
        FakeSession(id: 'thread-2')
          ..failures['title'] = StateError('the host is busy'),
        _UnreadableEvents(id: 'thread-2'),
      ]) {
        await open();
        project.session = failing;
        expect(await ask('thread-2'), isFalse);
        await pumpEventQueue();
        expect(state.notice.value?.text, contains('the host is busy'));
        expect(state.open.value.thread, 'thread-2');
        expect(state.thread.session, isNull);
      }
    });

    test('opens without its models when they cannot be read, and with the '
        'permissions it runs with', () async {
      project.failures['providers'] = StateError('the host is busy');
      session.mode = .fullAccess;
      await open();
      expect(state.notice.value?.text, contains('Could not read the models'));
      expect(state.thread.session, same(session));
      expect(state.thread.restricted.value, isFalse);
    });

    test('ends what the left thread was doing: its checkout, a rename and a '
        'fork that finish later', () async {
      await open();
      final left = state.thread;
      final renaming = project.gates['rename'] = Completer<void>();
      final forking = session.gates['fork'] = Completer<void>();
      unawaited(left.renameSession('Renamed'));
      final fork = left.fork(1);
      await pumpEventQueue();
      await switchTo(FakeSession(id: 'thread-2')..sessionTitle = 'Ops');
      expect(session.gitBackend.closed, isTrue);
      renaming.complete();
      forking.complete();
      await fork;
      await pumpEventQueue();
      expect(project.calls, isNot(contains('open ${session.forks.single}')));
      expect(state.open.value.thread, 'thread-2');
      expect(state.thread.sessionTitle.value, 'Ops');
    });
  });

  group('a new thread', () {
    test('is open under the id the app makes from the click on, and starts '
        'once under it, also when a follow-up is sent meanwhile', () async {
      final id = await openDraft();
      expect(id, matches(RegExp(r'^thread-[0-9a-f]{24}$')));
      final attaching = session.gates['subscribe'] = Completer<void>();
      final first = state.thread.send(_prompt);
      await pumpEventQueue();
      expect(await state.thread.send('Follow up.'), isFalse);
      attaching.complete();
      expect(await first, isTrue);
      expect(project.startThreads, [id]);
      expect(state.open.value.thread, id);
    });

    test('reuses the unsent draft of its start target with text and settings, '
        'and gives another target its own', () async {
      final id = await openDraft();
      state.composerDrafts.replace(_prompt);
      await state.thread.setModel(_haiku);
      state.newSession(start: (address: null, root: null));
      expect(state.open.value.thread, isNot(id));
      expect(state.composerDrafts.composer.text, isEmpty);
      expect(state.thread.restricted.value, isFalse);
      state.newSession(start: (address: null, root: acmeRoot));
      expect(state.open.value.thread, id);
      expect(state.composerDrafts.composer.text, _prompt);
      expect(state.thread.model.value, _haiku);
    });

    test('retried after a failed start opens the thread the host recorded, or '
        'starts again under the same id', () async {
      for (final recorded in [true, false]) {
        project.startThreads.clear();
        project.threadList = const [];
        final id = await openDraft();
        await failStart();
        if (recorded) project.threadList = [threadOf(id)];
        session.turnList = [if (recorded) turnOf(1)];
        expect(await state.thread.send(_prompt), !recorded);
        expect(project.startThreads, [id, if (!recorded) id]);
        expect(state.open.value.thread, id);
        expect(state.thread.session, isNotNull);
      }
    });

    test('whose start was refused after the host listed it launches again in '
        'the chosen worktree, and under a new id in another project', () async {
      final id = await openDraft();
      state.thread
        ..newWorktree.value = true
        ..base.value = 'main';
      project.threadList = [threadOf(id)];
      for (var refused = 0; refused < 2; refused++) {
        project.sessions[id] = FakeSession(id: id);
        project.failures['start'] = StateError('the host is busy');
        expect(await state.thread.send(_prompt), isFalse);
        expect(state.notice.value?.text, contains('the host is busy'));
      }
      expect(project.startThreads, [id, id]);
      expect(project.calls.last, contains('base=main'));

      state.chooseStartRoot('/work/beta-web');
      await pumpEventQueue();
      project.sessions[id] = FakeSession(id: id);
      expect(await state.thread.send(_prompt), isTrue);
      expect(project.startRoots, [acmeRoot, acmeRoot, '/work/beta-web']);
      expect(project.startThreads.last, isNot(id));
      expect(state.open.value.thread, project.startThreads.last);
    });

    test(
      'retried after a failed start starts in the project chosen since',
      () async {
        await openDraft();
        await failStart();
        state.chooseStartRoot('/work/beta-web');
        await pumpEventQueue();
        expect(await state.thread.send(_prompt), isTrue);
        expect(project.startRoots.last, '/work/beta-web');
      },
    );

    test(
      'left while its start fails starts when New thread returns to it',
      () async {
        final id = await openDraft();
        final starting = project.gates['start'] = Completer<void>();
        project.failures['start'] = StateError('the host is busy');
        final first = state.thread.send(_prompt);
        await pumpEventQueue();
        await leave();
        starting.complete();
        expect(await first, isFalse);
        state.newSession(start: (address: null, root: acmeRoot));
        expect(state.open.value.thread, id);
        project.session = FakeSession(id: id);
        expect(await state.thread.send(_prompt), isTrue);
        expect(state.thread.session?.id, id);
      },
    );

    test('after a Tide start fails is a fresh draft', () async {
      await state.loadStart();
      state.newSession(builtIn: true, start: (address: null, root: acmeRoot));
      await pumpEventQueue();
      final asked = state.open.value.thread;
      await failStart();
      state.newSession(start: (address: null, root: acmeRoot));
      expect(state.open.value.thread, isNot(asked));
    });

    test('without a project starts in a folder of its own, which a failed '
        'start removes again', () async {
      final threads = useFolders();
      await pumpEventQueue();
      await state.loadStart();
      project.failures['threads'] = StateError('the host is unreachable');
      await failStart();
      expect(threads.listSync(), isEmpty);
      expect(await state.thread.send(_prompt), isTrue);
      expect(Directory(project.startRoots.last).existsSync(), isTrue);
    });

    test(
      'without a project and without a folder store does not start',
      () async {
        await state.loadStart();
        expect(await state.thread.send(_prompt), isFalse);
        expect(
          state.notice.value?.text,
          contains('no folder for a thread without a project'),
        );
        expect(project.startThreads, isEmpty);
      },
    );

    test('left while its folder is made starts without holding its session '
        'open', () async {
      useFolders();
      await pumpEventQueue();
      await state.loadStart();
      final started = state.thread.send(_prompt);
      project.sessions['thread-2'] = FakeSession(id: 'thread-2');
      await state.openThread('thread-2', root: acmeRoot);
      await started;
      expect(project.startThreads, hasLength(1));
      expect(session.closed, isTrue);
      expect(state.open.value.thread, 'thread-2');
    });

    test('cannot be forked before it has a session, and says so', () async {
      await state.loadStart();
      await state.thread.fork(1);
      expect(
        state.notice.value?.text,
        contains('Failed to fork this response'),
      );
    });
  });

  group('the events of a thread', () {
    test('of a turn change it alone, and what comes while its end is read '
        'is read once', () async {
      await open();
      final turns = [for (var n = 1; n <= 40; n++) turnOf(n)];
      session.turnList = [
        ...turns.take(39),
        turnOf(40, status: .running, checkpoint: false),
      ];
      await emit(event(.turnStarted, 1, turn: 40));
      expect(state.thread.status.value, RunStatus.running);
      final before = session.reads['repositories']!;
      final reading = session.gates['repositories'] = Completer<void>();
      session
        ..calls.clear()
        ..tell(turnsChanged(2, [turnOf(40, checkpoint: false)]))
        ..tell(event(.turnCompleted, 2, turn: 40))
        ..tell(turnsChanged(3, [turns.last]))
        ..tell(turnsChanged(4, const []));
      await pumpEventQueue();
      expect(session.reads['repositories'], before + 1);
      reading.complete();
      await pumpEventQueue();
      expect(state.thread.turns.value, turns);
      expect(state.thread.status.value, RunStatus.idle);
      expect(session.reads['turns'], isNull);
      expect(session.reads['repositories'], before + 2);
      expect(session.reads['statistics'], isNull);
      expect(session.calls, isNot(contains(startsWith('changes '))));

      state.thread.statistics.addListener(() {});
      await pumpEventQueue();
      expect(session.reads['statistics'], 1);
    });

    test(
      'put the turns in the order the host names and drop the others',
      () async {
        await open();
        session
          ..tell(turnsChanged(1, [turnOf(1), turnOf(2), turnOf(3)]))
          ..tell(turnsChanged(2, const [], order: [3, 1]));
        await pumpEventQueue();
        expect(
          [for (final turn in state.thread.turns.value) turn.number],
          [3, 1],
        );
      },
    );

    test('that end a turn whose title cannot be read warn and still refresh '
        'the shown changes, statistics and list', () async {
      await open();
      state.thread.statistics.addListener(() {});
      state.thread.diff.changed.addListener(() {});
      session
        ..calls.clear()
        ..failures['title'] = StateError('the title is locked')
        ..stats = statisticsOf(turns: 5)
        ..turnList = [turnOf(1)];
      project.threadList = [threadOf('thread-1', title: 'Listed')];
      await emit(event(.turnCompleted, 1, turn: 1));
      expect(
        [for (final notice in state.notices.value) (notice.level, notice.text)],
        [
          (
            NoticeLevel.warning,
            'Could not read the title: Bad state: the title is locked',
          ),
        ],
      );
      expect(session.calls, contains(startsWith('changes ')));
      expect(state.thread.statistics.value?.turns, 5);
      expect(state.recent.value.single.thread.title, 'Listed');
    });

    test('received while a snapshot recovers survive it, an agent change '
        'included', () async {
      project.agentList = [agentOf('news-bot', thread: 'thread-1')];
      final delayed = _DelayedReads()..snapshotGate = Completer();
      await switchTo(delayed);
      await emit(event(.fellBehind, 1));
      await emit(event(.threadChanged, 1));
      await emit(replyStarted(2));
      await emit(textDelta(3, 'newer'));
      await emit(requestOpened(4, approvalOf('a1')));
      project.agentList = [
        agentOf('news-bot', title: 'Avalon', thread: 'thread-1'),
      ];
      await emit(event(.agentChanged, 0));
      delayed.snapshotGate!.complete(snapshotOf(sequence: 1));
      await pumpEventQueue();
      expect(state.thread.items.value.single.text.value, 'newer');
      expect(state.thread.request.value?.id, 'a1');
      expect(state.agents.list.value.single.agent.title, 'Avalon');
      expect(delayed.confirmed.last, 6, reason: 'the overtaken one too');
    });

    test('told before a page was read change nothing when they come after '
        'it', () async {
      session
        ..turnList = [turnOf(1, status: .running, checkpoint: false)]
        ..earlierItems['before'] = BridgeEarlierItems(
          transcript: [chatItem(item(7, .assistantMessage), 1, 'one two')],
          earlier: 'more',
          start: 7,
          sequence: 5,
        )
        ..current = snapshotOf(
          turns: session.turnList,
          earlier: 'before',
          start: 9,
        );
      await open();
      await emit(
        event(
          .itemStarted,
          3,
          turn: 1,
          place: 6,
          item: item(6, .assistantMessage),
        ),
      );
      await emit(textDelta(5, ' two', of: 7));
      await emit(textDelta(6, ' three', of: 7));
      expect(state.thread.items.value.single.text.value, 'one two three');
    });

    test('from before the window wait for their page, also while the window '
        'is empty', () async {
      session
        ..turnList = [for (var turn = 1; turn <= 3; turn++) turnOf(turn)]
        ..failures['earlier'] = StateError('the connection was lost')
        ..current = snapshotOf(
          turns: session.turnList,
          earlier: 'before',
          start: 3000,
        );
      await open();
      BridgeEvent started(int sequence, int place) => event(
        .itemStarted,
        sequence,
        turn: 3,
        place: place,
        item: item(sequence, .assistantMessage),
      );
      await emit(started(1, 2999));
      expect(state.thread.items.value, isEmpty);
      await emit(started(2, 3000));
      expect(
        [
          for (final row in state.thread.items.value)
            if (row.turnEnd == null) row.id,
        ],
        [2],
      );
    });

    test('change only the turn they belong to', () async {
      session
        ..turnList = [turnOf(1), turnOf(2, status: .running, checkpoint: false)]
        ..current = snapshotOf(
          transcript: [userMessage(1, 'One'), reply(1, 'Two')],
          turns: session.turnList,
        );
      await open();
      final first = state.thread.items.value.parts.first;
      BridgeItem call({bool ended = false}) =>
          item(90, .commandExecution, ended: ended);
      await emit(event(.itemStarted, 1, turn: 2, item: call()));
      final started = state.thread.items.value;
      expect([for (final item in started) item.id], [11, 12, -1, 90]);
      await emit(event(.itemCompleted, 2, item: call(ended: true)));
      final ended = state.thread.items.value;
      expect(ended.parts.first, same(first));
      expect(ended.parts.last, isNot(same(started.parts.last)));
      expect(ended.last.state, StepStatus.completed);
    });

    test('that come with a snapshot start the Chat over from it, without '
        'another read', () async {
      final delayed = _DelayedReads()..snapshotGate = Completer();
      await switchTo(delayed);
      await emit(replyStarted(1));
      await emit(event(.fellBehind, 1));
      await emit(textDelta(2, 'lost'));
      await emit(
        BridgeEvent(
          kind: .fellBehind,
          sequence: 0,
          turns: const [],
          snapshot: snapshotOf(sequence: 5, requests: [approvalOf('a1')]),
        ),
      );
      expect(state.thread.request.value?.id, 'a1');
      expect(state.thread.items.value, isEmpty);
      expect(delayed.confirmed.last, 4);
      await emit(replyStarted(6));
      await emit(textDelta(7, 'next'));
      delayed.snapshotGate!.complete(snapshotOf(sequence: 1));
      await pumpEventQueue();
      expect(state.thread.items.value.single.text.value, 'next');
      expect(state.thread.request.value?.id, 'a1');
      expect(delayed.snapshots, 1, reason: 'only the first gap asked for one');
    });

    test('go on after a snapshot that came while the thread was read for a '
        'second gap', () async {
      final delayed = _DelayedReads()..snapshotGate = Completer();
      await switchTo(delayed);
      await emit(event(.fellBehind, 1));
      await emit(event(.fellBehind, 2));
      await emit(
        BridgeEvent(
          kind: .fellBehind,
          sequence: 0,
          turns: const [],
          snapshot: snapshotOf(sequence: 5),
        ),
      );
      delayed.snapshotGate!.complete(snapshotOf(sequence: 1));
      await pumpEventQueue();
      await emit(replyStarted(6));
      await emit(textDelta(7, 'next'));
      expect(state.thread.items.value.single.text.value, 'next');
    });

    test('whose reads a lost connection cut off are read again once the stream '
        'goes on, and only then', () async {
      session.turnList = [turnOf(1)];
      await open();
      await emit(replyStarted(1));
      session
        ..failures['snapshot'] = StateError('the connection was lost')
        ..failures['repositories'] = StateError('the connection was lost');
      await emit(event(.turnCompleted, 2, turn: 1));
      await emit(event(.rolledBack, 3));
      expect(state.thread.items.value.map((row) => row.id), contains(1));
      final reads = {...session.reads};
      await emit(event(.agentChanged, 0));
      expect(state.thread.items.value, isEmpty);
      expect(
        session.reads['repositories'],
        greaterThan(reads['repositories']!),
      );
      final settled = {...session.reads};
      await emit(event(.agentChanged, 0));
      expect(session.reads['repositories'], settled['repositories']);
    });

    test('missed in a stream gap are read after it: a rename and the pending '
        'requests', () async {
      session
        ..sessionTitle = 'Old name'
        ..current = snapshotOf(requests: [approvalOf('a1')]);
      await open();
      session.sessionTitle = 'New name';
      var published = 0;
      state.thread.requests.addListener(() => published++);
      await emit(event(.fellBehind, 1));
      expect(state.thread.sessionTitle.value, 'New name');
      expect(state.thread.requests.value.single.id, 'a1');
      expect(published, 1);

      await emit(replyStarted(2));
      await emit(textDelta(3, 'streaming'));
      expect(published, 1, reason: 'text leaves the requests alone');
    });

    test('a secret request waits apart from approvals and questions', () async {
      session.current = snapshotOf(
        requests: [approvalOf('a1'), secretOf('s1')],
      );
      await open();
      final thread = state.thread;
      expect([for (final r in thread.requests.value) r.id], ['a1']);
      expect(thread.secretRequest.value?.id, 's1');
      await emit(requestResolved(2, 'a1'));
      expect(thread.request.value, isNull);
      expect(thread.status.value, RunStatus.waitingForYou);
      await emit(requestResolved(3, 's1'));
      expect(thread.secretRequest.value, isNull);
      expect(thread.status.value, RunStatus.idle);
      await emit(requestOpened(4, secretOf('s2')));
      expect(thread.secretRequest.value?.id, 's2');
      expect(thread.requests.value, isEmpty);
    });
  });

  group('the model and permissions of a thread', () {
    List<String> applied() => [
      for (final call in session.calls)
        if (RegExp('^(model|permissions|send|steer) ').hasMatch(call)) call,
    ];

    test('a model pick shows at once, and the next pick and message wait for '
        'it', () async {
      session.chosen = _haiku;
      await open();
      final applying = session.gates['setModel'] = Completer<void>();
      final first = state.thread.setModel(_opus);
      expect(state.thread.model.value, _opus);
      final second = state.thread.setModel(choiceOf('gpt-6.2-sol'));
      final sent = state.thread.send('Go on.');
      await pumpEventQueue();
      expect(session.calls, isNot(contains('send Go on.')));
      applying.complete();
      await Future.wait([first, second]);
      expect(await sent, isTrue);
      expect(applied(), [
        'model claude-opus-5-5',
        'model gpt-6.2-sol',
        'send Go on.',
      ]);
    });

    test('refused model picks return to the model in effect and keep a waiting '
        'message back', () async {
      session
        ..chosen = _haiku
        ..modelError = 'the model is gone';
      await open();
      final picks = [
        state.thread.setModel(_opus),
        state.thread.setModel(choiceOf('gpt-6.2-sol')),
      ];
      final sent = state.thread.send('Go on.');
      await Future.wait(picks);
      expect(state.thread.model.value, _haiku);
      expect(await sent, isFalse);
      expect(session.calls, isNot(contains('send Go on.')));
      expect(
        state.notice.value?.text,
        'Could not apply the model selection: the model is gone',
      );
    });

    for (final mode in [
      null,
      BridgePermissions.supervised,
      BridgePermissions.auto,
      BridgePermissions.autoAcceptEdits,
    ]) {
      test('only enabling auto-resume needs Full Access ($mode)', () async {
        await open();
        session.mode = mode;
        await state.thread.recoverFromLimit(resume: true);
        expect(state.thread.restricted.value, isTrue);
        await state.thread.recoverFromLimit(resume: false);
        await state.thread.recoverFromLimit(snooze: true);
        await state.thread.recoverFromLimit(snooze: false);
        session.mode = .fullAccess;
        await state.thread.recoverFromLimit(resume: true);
        expect(session.calls.where((call) => call.startsWith('recover ')), [
          'recover resume=false snooze=null',
          'recover resume=null snooze=true',
          'recover resume=null snooze=false',
          'recover resume=true snooze=null',
        ]);
      });

      test('reopen and steer preserve $mode until operator action', () async {
        session.mode = mode;
        await open();
        await leave();
        await open();
        expect(state.thread.restricted.value, isTrue);
        expect(await state.thread.send('Go on.', steer: true), isFalse);
        expect(await state.thread.send('Again'), isFalse);
        expect(applied(), isEmpty);
        expect(session.mode, mode);
        session.mode = .fullAccess;
        expect(await state.thread.send('Go on.', steer: true), isTrue);
        expect(applied(), ['steer Go on.']);
      });
    }
  });

  group('the composer defaults', () {
    Future<(SessionState, ChatSettingsController)> composerWith(
      ChatSettings settings,
    ) async {
      final chat = ChatSettingsController(settings);
      final composer = SessionState(project, chatSettings: chat);
      await pumpEventQueue();
      await composer.loadStart();
      return (composer, chat);
    }

    BridgeProvider provider(
      String instance,
      String model, {
      bool available = true,
    }) => BridgeProvider(
      instance: instance,
      driver: instance,
      name: instance,
      available: available,
      models: [modelOf(model, model)],
    );

    test('follow a change to their own setting and keep the choice when '
        'another changes', () async {
      project.providerList = [
        providerOf(
          models: [
            for (final id in [
              'claude-opus-5-5',
              'claude-haiku',
              'claude-sonnet',
            ])
              modelOf(id, id),
          ],
        ),
      ];
      final (composer, chat) = await composerWith(
        ChatSettings(newThreadModel: _haiku),
      );
      final thread = composer.thread;
      expect(thread.restricted.value, isFalse);
      await thread.setModel(_opus);
      chat.value = chat.value.copyWith(toolCalls: .hideAll);
      expect(thread.restricted.value, isFalse);
      expect(thread.model.value, _opus);

      chat.value = chat.value.copyWith(
        newThreadModel: () => choiceOf('claude-sonnet'),
      );
      expect(thread.restricted.value, isFalse);
      expect(thread.model.value, choiceOf('claude-sonnet'));

      chat.value = chat.value.copyWith(newThreadModel: () => null);
      expect(thread.model.value, _opus);
      composer.newSession();
      expect(composer.thread.model.value, _opus);
    });

    test('start with the fallback model while the wanted one is out of usage, '
        'until another is picked or the limit resets', () async {
      final spare = choiceOf('claude-sonnet');
      project
        ..providerList = [
          providerOf(
            models: [
              modelOf('claude-opus-5-5', 'Claude Opus 5.5'),
              modelOf('claude-sonnet', 'Claude Sonnet'),
            ],
          ),
        ]
        ..fallbackFor = (wanted, _) => wanted.model == 'claude-opus-5-5'
            ? BridgeModelFallback(choice: spare, provider: 'Claude')
            : null;
      final (composer, _) = await composerWith(const ChatSettings());
      expect(composer.thread.model.value, spare);
      expect(composer.thread.fallback.value?.provider, 'Claude');
      expect(composer.thread.fallback.value?.wanted.model, 'claude-opus-5-5');

      composer.newSession();
      await pumpEventQueue();
      expect(composer.thread.model.value, spare);
      expect(composer.thread.fallback.value, isNotNull);

      await composer.openThread('thread-1', root: acmeRoot);
      composer.thread.fallback.value = ModelStandIn(
        wanted: choiceOf('claude-opus-5-5'),
        provider: 'Claude',
      );
      await composer.thread.setModel(_opus);
      expect(composer.thread.fallback.value, isNull);
      expect(composer.thread.wantedModel, _opus);
      composer.newSession();
      await pumpEventQueue();

      final limited = project.fallbackFor;
      project.fallbackFor = null;
      await composer.loadStart();
      expect(composer.thread.model.value?.model, 'claude-opus-5-5');
      expect(composer.thread.fallback.value, isNull);

      project.fallbackFor = limited;
      await composer.thread.setModel(_opus);
      await composer.loadStart();
      expect(composer.thread.model.value, _opus);
      expect(composer.thread.fallback.value, isNull);
    });

    test('keep the wanted model in a project that switched the fallback off, '
        'also when the answer for the project before comes late', () async {
      final late = Completer<void>();
      project
        ..providerList = [
          providerOf(
            models: [
              modelOf('claude-opus-5-5', 'Claude Opus 5.5'),
              modelOf('claude-sonnet', 'Claude Sonnet'),
            ],
          ),
        ]
        ..fallbackFor = (_, root) => root == acmeRoot
            ? null
            : BridgeModelFallback(
                choice: choiceOf('claude-sonnet'),
                provider: 'Claude',
              );
      final (composer, _) = await composerWith(const ChatSettings());
      composer.chooseStartRoot(null);
      await pumpEventQueue();
      expect(composer.thread.fallback.value, isNotNull);

      project.gates['modelFallback'] = late;
      unawaited(composer.loadStart());
      await pumpEventQueue();
      project.gates.remove('modelFallback');
      composer.chooseStartRoot(acmeRoot);
      await pumpEventQueue();
      late.complete();
      await pumpEventQueue();
      expect(composer.thread.model.value?.model, 'claude-opus-5-5');
      expect(composer.thread.fallback.value, isNull);
    });

    test(
      'use a saved model only while an available provider offers it',
      () async {
        for (final (providers, expected) in [
          ([provider('claudeAgent', 'claude-opus-5-5')], 'claude-opus-5-5'),
          (
            [
              provider('claudeAgent', 'claude-haiku', available: false),
              provider('other', 'other-model'),
            ],
            'other-model',
          ),
        ]) {
          project.providerList = providers;
          final (composer, _) = await composerWith(
            ChatSettings(newThreadModel: _haiku),
          );
          expect(composer.thread.model.value?.model, expected);
        }
      },
    );
  });

  group('a citation source', () {
    const id = 'studio-thread';
    late FakeSession source;
    late FakeAgentHost studio;

    FakeAgentHost hostOf(String environment, FakeSession session) =>
        FakeAgentHost(session: session)
          ..environment = environment
          ..threadList = [threadOf(id, title: 'Studio work')];

    setUp(() {
      source = FakeSession(id: id);
      studio = hostOf('studio-env', source);
    });

    Future<void> openSource() async {
      await state.openSource(id, environment: 'studio-env');
      await pumpEventQueue();
    }

    test('opens on the agent host its citation recorded, past hosts that '
        'cannot be read or differ', () async {
      final reconnecting = hostOf('studio-env', FakeSession(id: id))
        ..failures['environmentId'] = StateError('reconnecting');
      await expectLater(
        state.addHost('ws://reconnecting:3774', reconnecting),
        throwsStateError,
      );
      final broken = hostOf('studio-env', FakeSession(id: id));
      await state.addHost('ws://broken:3774', broken);
      await state.addHost('ws://else:3774', hostOf('b', FakeSession(id: id)));
      await state.addHost('ws://studio:3774', studio);
      await open();
      broken.failures['threads'] = StateError('reconnecting');
      await openSource();
      expect(state.thread.session, same(source));
      expect(state.notice.value, isNull);
    });

    test('opens its own thread even when the open one has the same id in '
        'another environment', () async {
      project.environment = 'other-env';
      await switchTo(FakeSession(id: id));
      await state.addHost('ws://studio:3774', studio);
      await openSource();
      expect(state.thread.session, same(source));
    });

    test('found after a newer selection does not take over', () async {
      await state.addHost('ws://studio:3774', studio);
      await open();
      final lookup = studio.gates['threads'] = Completer<void>();
      final cited = openSource();
      await pumpEventQueue();
      await leave();
      lookup.complete();
      await cited;
      expect(state.thread.session?.id, 'thread-2');
    });
  });

  test('clearing the notices empties the status bar at once', () async {
    state
      ..notify(.error, 'first')
      ..notify(.warning, 'second')
      ..clearNotices();
    expect(state.notice.value, isNull);
    expect(state.notices.value, isEmpty);
  });

  test('starring a model saves it on the host, and starring it again removes '
      'it', () async {
    await open();
    const opus = BridgeModelFavorite(
      provider: 'anthropic',
      model: 'claude-opus-5-5',
    );
    await state.thread.toggleFavorite(opus);
    expect(project.favoriteList, [opus]);
    await state.thread.toggleFavorite(opus);
    expect(state.thread.favorites.value, isEmpty);
    expect(project.favoriteList, isEmpty);
  });

  test('a new thread chosen on one agent host does not start on another that '
      'answers at its address', () async {
    state.newSession(start: (address: null, root: acmeRoot));
    final draft = state.thread;
    await state.loadStart();
    final other = FakeAgentHost()..environment = 'env-other';
    await state.addHost(null, other);
    expect(await draft.send('Fix login'), isFalse);
    expect(other.calls, isNot(contains(startsWith('start '))));
    expect(state.notice.value!.text, contains('Another agent host answers'));
  });

  test('choosing an address again while it is offline keeps the draft with the '
      'agent host it was made for', () async {
    state.newSession(start: (address: null, root: acmeRoot));
    final draft = state.thread;
    await state.loadStart();
    state.failHost(null, 'offline');
    await state.startOn(null);
    expect(draft.startRoot.value, acmeRoot);
    final other = FakeAgentHost()..environment = 'env-other';
    await state.addHost(null, other);
    expect(await draft.send('Fix login'), isFalse);
    expect(other.startRoots, isEmpty);
    final again = FakeAgentHost()..environment = project.environment;
    await state.addHost(null, again);
    await draft.send('Fix login');
    expect(again.startRoots, [acmeRoot]);
  });

  test('a thread without a project starts on This Mac only, whichever agent '
      'host the picker remembers', () async {
    useFolders();
    await pumpEventQueue();
    final studio = FakeAgentHost()..environment = 'env-studio';
    await state.addHost('studio', studio);
    await state.startOn('studio');
    state.chooseStartRoot(acmeRoot, environment: 'env-studio');
    state.chooseStartRoot(null, environment: 'env-studio');
    expect(state.startAddress, 'studio');
    expect(state.composerEnvironment, project.environment);
    final draft = state.thread;
    await state.loadStart();
    final other = FakeAgentHost()..environment = 'env-other';
    await state.addHost(null, other);
    expect(await draft.send('Fix login'), isFalse);
    expect([...other.startRoots, ...studio.startRoots], isEmpty);
    state.newSession(
      start: (address: 'studio', root: null),
      environment: 'env-studio',
    );
    await state.loadStart();
    await state.thread.send('Fix login');
    expect(other.startRoots, hasLength(1));
    expect(studio.startRoots, isEmpty);
  });

  test('a thread without a project waits for This Mac when a remembered agent '
      'host connects first', () async {
    final started = SessionState(null, startsOn: 'studio');
    addTearDown(started.dispose);
    await started.addHost(
      'studio',
      FakeAgentHost()..environment = 'env-studio',
    );
    expect(started.composerEnvironment, isNull);
    await started.addHost(null, project);
    expect(started.composerEnvironment, project.environment);
  });

  test('a thread that is archived or deleted forgets the Browser annotations '
      'it has not sent', () async {
    project.threadList = [threadOf('thread-1')];
    await state.loadStart();
    for (final end in [
      () => state.archive(state.thread.listed!, archived: true),
      () => state.delete(state.thread.listed!, worktree: false),
    ]) {
      await open();
      state.thread.annotate(
        BridgePreviewAnnotation(
          pageUrl: 'https://example.com',
          comment: 'Make this larger.',
          elements: const [],
          regionCount: 0,
          strokeCount: 0,
          styleChanges: const [],
        ),
        send: false,
      );
      await end();
      await open();
      expect(state.annotations.value, isEmpty);
    }
  });

  test('a handed-off thread opens on the click and fills when its host '
      'answers', () async {
    final studio = FakeAgentHost(session: FakeSession(id: 'thread-9'))
      ..environment = 'studio-env'
      ..threadList = [threadOf('thread-9', title: 'Plans')];
    final bare = SessionState(null)..openHost = (_) async => studio;
    addTearDown(bare.dispose);
    await bare.addHost('ws://studio:3774', studio);
    final listing = studio.gates['threads'] = Completer<void>();
    final opening = bare.openHandoffTarget(
      const BridgeHandoff(
        state: .departed,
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
    expect(bare.thread.session?.id, 'thread-9');
  });

  test('the Uncommitted scope reads again when the status changes', () async {
    await open();
    state.thread.diff.changed.addListener(() {});
    final git = session.gitBackend..changes = [fileOf('a.dart')];
    await state.thread.showTurns(const UncommittedChanges());
    List<String>? changed() => [
      for (final file in state.thread.diff.changed.value ?? const []) file.path,
    ];
    expect(changed(), ['a.dart']);
    git
      ..changes = [fileOf('a.dart'), fileOf('b.dart')]
      ..change(gitStatusOf(changes: [fileOf('b.dart')]));
    await pumpEventQueue();
    expect(changed(), ['a.dart', 'b.dart']);
    git.patches['a.dart'] = '@@ -0,0 +1 @@\n+uncommitted';
    final patch = await state.thread.patch(fileOf('a.dart'));
    expect(patch.lines.text, endsWith('uncommitted'));
  });
}
