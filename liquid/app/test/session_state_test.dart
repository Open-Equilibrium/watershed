import 'dart:async';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/chat_settings.dart';
import 'package:liquid/src/rust/api/events.dart';
import 'package:liquid/src/rust/api/handoff.dart';
import 'package:liquid/src/rust/api/session.dart';
import 'package:liquid/src/rust/api/thread.dart';
import 'package:liquid/src/rust/api/thread_tools.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/session/thread_folders.dart';

import 'fake_backend.dart';
import 'sets_kit.dart' show hiring, hostSetsOf;

const _prompt = 'Plan the release.';
final _haiku = choiceOf('claude-haiku');

const _departed = BridgeHandoff(
  state: .departed,
  handoffId: 'handoff-1',
  environmentId: 'studio-env',
  label: 'Studio',
  threadId: 'thread-9',
);

class _UnreadableEvents({super.id}) extends FakeSession {
  @override
  Stream<BridgeEvent> events(int subscription) =>
      throw StateError('the host is busy');
}

class _EndedEvents() extends FakeSession {
  @override
  Stream<BridgeEvent> events(int subscription) => const Stream.empty();
}

class _DelayedReads() extends FakeSession {
  Completer<BridgeSnapshot>? snapshotGate;

  @override
  Future<BridgeSnapshot> snapshot() => snapshotGate?.future ?? super.snapshot();
}

void main() {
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

  Future<void> switchTo(FakeSession next) async {
    project.session = next;
    await state.openThread(next.id, root: acmeRoot);
    await pumpEventQueue();
  }

  Future<void> open() => switchTo(session);
  test(
    'an unexpected end of chat events reports the lost connection',
    () async {
      var lost = false;
      state.onHostLost = (_) => lost = true;
      await switchTo(_EndedEvents());
      expect(lost, isTrue);
    },
  );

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

  test('a message whose answer was lost keeps its ID until it is '
      'sent', () async {
    await open();
    session.sendError = 'The host closed before it answered.';
    expect(await state.thread.send(_prompt), isFalse);
    expect(state.notice.value!.text, contains('could not confirm'));
    session.sendError = null;
    expect(await state.thread.send(_prompt), isTrue);
    expect(await state.thread.send(_prompt), isTrue);
    final [first, again, next] = session.sendIds;
    expect(again, first);
    expect(next, isNot(first));
  });

  test('the provider catalog is asked with the tool switches of the open '
      'thread', () async {
    const mailOff = BridgeToolChanges(
      skills: [],
      servers: [BridgeToolSwitch(name: 'mail', enabled: false)],
    );
    session
      ..chosen = choiceOf('claude-opus-5-5')
      ..tools = const BridgeThreadTools(
        kind: .custom,
        changes: mailOff,
        pending: false,
      );
    await open();
    await state.thread.providerCatalog();
    expect(project.catalogTools.single.$2, mailOff);
  });

  test('a fork or a set picked in a left thread stays out of the shown '
      'one', () async {
    await open();
    final left = state.thread;
    final forking = session.gates['fork'] = Completer<void>();
    final fork = left.fork(1);
    await pumpEventQueue();
    await leave();
    forking.complete();
    await fork;
    expect(project.calls, isNot(contains('open ${session.forks.single}')));
    expect(await left.tools.pick('set-everyday'), isFalse);
  });

  test('a thread with unreadable events is left without a session', () async {
    const away = 'ws://elsewhere:3774';
    final opened = state.openThread('thread-2', address: away, root: acmeRoot);
    expect(await opened, isFalse);
    project.session = _UnreadableEvents(id: 'thread-2');
    await state.openThread('thread-2', root: acmeRoot);
    await pumpEventQueue();
    expect(state.thread.session, isNull);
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

    test('on a branch stays there and only the same branch reopens '
        'it', () async {
      await openDraft();
      project.threadList = [
        threadOf('login', branch: 'fix/login', worktree: '/work/trees/login'),
      ];
      await state.loadThreads();
      final listed = state.recent.value.single;
      state.newThreadOnBranch(listed);
      final onBranch = state.thread;
      state.composerDrafts.replace(_prompt);

      state.newSession(start: (address: null, root: listed.root));
      expect(state.thread, isNot(same(onBranch)));
      expect(state.thread.worktree.value, isNull);
      expect(state.thread.newWorktree.value, isTrue);
      expect(state.composerDrafts.composer.text, isEmpty);

      state.newThreadOnBranch(listed);
      expect(state.thread, same(onBranch));
      expect(onBranch.worktree.value, '/work/trees/login');
      expect(onBranch.base.value, 'fix/login');
      expect(state.composerDrafts.composer.text, _prompt);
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
      await state.loadStart();
      expect(await state.thread.send(_prompt), isFalse);
      expect(project.startThreads, isEmpty);
      final threads = useFolders();
      await pumpEventQueue();
      await state.loadStart();
      project.failures['threads'] = StateError('the host is unreachable');
      await failStart();
      expect(threads.listSync(), isEmpty);
      expect(await state.thread.send(_prompt), isTrue);
      expect(Directory(project.startRoots.last).existsSync(), isTrue);
    });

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
  });

  group('the events of a thread', () {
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
      for (final (sequence, text) in [(5, ' two'), (6, ' three')]) {
        final of = item(7, .assistantMessage);
        await emit(event(.contentDelta, sequence, item: of, text: text));
      }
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

    test('that come with a snapshot outlast the slower read it '
        'overtook', () async {
      final delayed = _DelayedReads()..snapshotGate = Completer();
      await switchTo(delayed);
      await emit(event(.fellBehind, 1));
      await emit(
        BridgeEvent(
          kind: .fellBehind,
          sequence: 0,
          turns: const [],
          snapshot: snapshotOf(sequence: 5, requests: [approvalOf('a1')]),
        ),
      );
      delayed.snapshotGate!.complete(snapshotOf(sequence: 1));
      await pumpEventQueue();
      expect(state.thread.request.value?.id, 'a1');
    });

    test('that tell of a host change reread its sets', () async {
      project.hostSets = hostSetsOf();
      await open();
      project.hostSets = hostSetsOf(defaultSet: hiring.id);
      await emit(event(.agentChanged, 0));
      expect(state.thread.tools.sets?.defaultSet, hiring.id);
    });

    test('put the turns in the order the host names', () async {
      await open();
      session
        ..tell(turnsChanged(1, [turnOf(1), turnOf(2), turnOf(3)]))
        ..tell(turnsChanged(2, const [], order: [3, 1]));
      await pumpEventQueue();
      expect(state.thread.turns.value.map((turn) => turn.number), [3, 1]);
    });

    test('that end an item refresh its turn, and turn ends during a read are '
        'read once', () async {
      await open();
      final of = item(90, .commandExecution);
      await emit(event(.itemStarted, 1, turn: 1, item: of));
      final started = state.thread.items.value;
      final ended = item(90, .commandExecution, ended: true);
      await emit(event(.itemCompleted, 2, item: ended));
      expect(
        state.thread.items.value.parts.last,
        isNot(same(started.parts.last)),
      );
      final before = session.reads['repositories']!;
      session.gates['repositories'] = Completer<void>();
      session.failures['title'] = StateError('the title is locked');
      await emit(event(.turnCompleted, 3, turn: 1));
      await emit(event(.turnCompleted, 4, turn: 1));
      expect(session.reads['repositories'], before + 1);
      expect(state.notice.value?.text, startsWith('Could not read the title'));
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

    test('the composer keeps the wanted model in a project that switched the fallback off, '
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
      final composer = SessionState(
        project,
        chatSettings: ChatSettingsController(const ChatSettings()),
      );
      await pumpEventQueue();
      await composer.loadStart();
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
  });

  group('the model and permissions of a thread', () {
    test('a picked model outlasts the fallback and a change of another '
        'setting', () async {
      final spare = choiceOf('claude-sonnet');
      final opus = choiceOf('claude-opus-5-5');
      project
        ..providerList = [
          providerOf(
            models: [
              modelOf('claude-opus-5-5', 'Claude Opus 5.5'),
              modelOf('claude-sonnet', 'Claude Sonnet'),
            ],
          ),
        ]
        ..fallbackFor = (wanted, _) => wanted.model == opus.model
            ? BridgeModelFallback(choice: spare, provider: 'Claude')
            : null;
      final chat = ChatSettingsController(const ChatSettings());
      final composer = SessionState(project, chatSettings: chat);
      await pumpEventQueue();
      await composer.loadStart();
      expect(composer.thread.model.value, spare);

      await composer.thread.setModel(opus);
      expect(composer.thread.model.value, opus);
      chat.value = chat.value.copyWith(toolCalls: .hideAll);
      await pumpEventQueue();
      expect(composer.thread.model.value, opus);
      await composer.loadStart();
      expect(composer.thread.model.value, opus);
    });

    List<String> applied() => [
      for (final call in session.calls)
        if (RegExp('^(model|permissions|send|steer) ').hasMatch(call)) call,
    ];

    test('a message waits for a model pick and stays back when it is '
        'refused', () async {
      session.chosen = _haiku;
      await open();
      final applying = session.gates['setModel'] = Completer<void>();
      unawaited(state.thread.setModel(choiceOf('claude-opus-5-5')));
      final sent = state.thread.send('Go on.');
      await pumpEventQueue();
      expect(session.calls, isNot(contains('send Go on.')));
      session.modelError = 'the model is gone';
      applying.complete();
      expect(await sent, isFalse);
    });

    test('a refused set keeps a waiting message back, but not a set picked '
        'meanwhile', () async {
      await open();
      Completer<void> refuseNext() {
        session.failures['setTools'] = StateError('busy');
        return session.gates['setTools'] = Completer<void>();
      }

      var applying = refuseNext();
      unawaited(state.thread.tools.pick('set-everyday'));
      final sent = state.thread.send('Go on.');
      await pumpEventQueue();
      applying.complete();
      expect(await sent, isFalse);

      applying = refuseNext();
      unawaited(state.thread.tools.pick('set-everyday'));
      final picked = state.thread.tools.pick('set-hiring');
      applying.complete();
      await picked;
      expect(session.tools?.setId, 'set-hiring');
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

    test('opens its own thread even when the open one has the same id in '
        'another environment', () async {
      project.environment = 'other-env';
      await switchTo(FakeSession(id: id));
      final broken = hostOf('studio-env', FakeSession(id: id));
      await state.addHost('ws://broken:3774', broken);
      await state.addHost('ws://studio:3774', studio);
      broken.failures['threads'] = StateError('reconnecting');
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
      ..notify(.warning, 'second', until: Completer<void>().future)
      ..clearNotices();
    expect(state.notice.value, isNull);
    state.dismissNotice();
    expect(state.notice.value, isNull);
    expect(state.notices.value, isEmpty);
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

  test('removed hosts stop receiving drafts and new threads', () async {
    await state.addHost('studio', FakeAgentHost()..environment = 'studio');
    final first = state.newSession(
      start: (address: 'studio', root: '/srv/site'),
    );
    state.composerDrafts.merge(draftOfThread(first.key), 'Keep this');
    state.newSession(start: (address: 'studio', root: '/srv/lib'));
    await state.removeHost('studio');
    expect((first.startAddress, first.startRoot.value), (null, null));
    expect(state.composerDrafts.holds(draftOfThread(first.key)), isTrue);
    expect((state.startAddress, state.startRoot.value), (null, null));
    expect(state.newSession(fresh: true).startAddress, isNull);
  });

  test('choosing an address again while it is offline keeps the draft with its '
      'own agent host', () async {
    state.newSession(start: (address: null, root: acmeRoot));
    final draft = state.thread;
    await state.loadStart();
    state.failHost(null, 'offline');
    await state.startOn(null);
    final other = FakeAgentHost()..environment = 'env-other';
    await state.addHost(null, other);
    expect(await draft.send('Fix login'), isFalse);
    expect(other.startRoots, isEmpty);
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
    'a thread that could not open opens once its host answers again',
    () async {
      project.openError = StateError('the host is gone');
      await open();
      expect(state.thread.openFailed.value, isTrue);
      await state.addHost(null, FakeAgentHost(session: session));
      await pumpEventQueue();
      expect(state.thread.session?.id, session.id);
    },
  );

  test('a handed-off thread opens on the click and fills when its host '
      'answers', () async {
    final studio = FakeAgentHost(session: FakeSession(id: 'thread-9'))
      ..environment = 'studio-env'
      ..threadList = [threadOf('thread-9', title: 'Plans')];
    final bare = SessionState(null)..openHost = (_) async => studio;
    addTearDown(bare.dispose);
    await bare.addHost('ws://studio:3774', studio);
    studio.openError = StateError('the host is busy');
    Future<void> open() => bare.openHandoffTarget(_departed);
    await open();
    expect(bare.thread.openFailed.value, isTrue);
    bare.newSession();
    studio.openError = null;
    final listing = studio.gates['threads'] = Completer<void>();
    final opening = open();
    await pumpEventQueue();
    expect(bare.open.value, (environment: 'studio-env', thread: 'thread-9'));
    listing.complete();
    await opening;
    await pumpEventQueue();
    expect(bare.thread.session?.id, 'thread-9');
  });
}
