import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/chat_settings.dart';
import 'package:liquid/src/diff/turn_scope.dart';
import 'package:liquid/src/rust/api/events.dart';
import 'package:liquid/src/rust/api/session.dart';
import 'package:liquid/src/rust/api/thread.dart';
import 'package:liquid/src/session/session_state.dart';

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

class SlowCancel extends FakeSession {
  SlowCancel({super.id});

  Completer<void>? cancelGate;

  @override
  Stream<BridgeEvent> events(int subscription) =>
      StreamController<BridgeEvent>(onCancel: () => cancelGate?.future).stream;
}

void main() {
  late FakeSession session;
  late FakeAgentHost project;
  late SessionState state;

  setUp(() {
    session = FakeSession();
    project = FakeAgentHost(session: session);
    state = SessionState(project);
  });

  Future<void> open([BridgeSnapshot? snapshot]) async {
    if (snapshot != null) session.current = snapshot;
    await state.open('thread-1', root: acmeRoot);
    await pumpEventQueue();
  }

  void expectNotice(String text) => expect(state.notice.value?.text, text);

  Future<void> switchTo(FakeSession next) async {
    project.session = next;
    await state.open(next.id, root: acmeRoot);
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

      expect(state.status.value, RunStatus.idle);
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
          (state.items.value.single.text.value, state.request.value?.id),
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
        state.requests.addListener(() => published++);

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
      state.requests.addListener(() => published++);

      session.emit(event(BridgeEventKind.fellBehind, 1));
      await pumpEventQueue();
      expect(published, 1);
      expect(state.requests.value.single.id, 'a1');
    });

    test('a refused model or permission change keeps the old one', () async {
      session.chosen = choiceOf('claude-haiku');
      await open();
      session.modelError = 'the model is gone';
      await state.setModel(choiceOf('claude-opus-5-5'));
      expect(state.model.value, choiceOf('claude-haiku'));
      expectNotice('Could not apply the model selection: the model is gone');
      session.permissionsError = 'the agent is busy';
      state.permissions.value = BridgePermissions.fullAccess;

      await state.setPermissions(BridgePermissions.supervised);

      expect(state.permissions.value, BridgePermissions.fullAccess);
      expectNotice('Could not change the permissions: the agent is busy');

      session.permissionsError = null;
      await state.setPermissions(BridgePermissions.supervised);
      expect(state.permissions.value, BridgePermissions.supervised);
    });
  });

  group('the composer permission', () {
    test('the first composer starts with the saved permission setting', () {
      final fresh = SessionState(
        project,
        chatSettings: ChatSettingsController(
          const ChatSettings(newThreadPermissions: BridgePermissions.auto),
        ),
      );
      expect(fresh.permissions.value, BridgePermissions.auto);
    });

    test('an unrelated Chat setting keeps the composer choice, and a change '
        'to the permission setting applies it', () async {
      final chat = ChatSettingsController(
        const ChatSettings(newThreadPermissions: BridgePermissions.fullAccess),
      );
      final composer = SessionState(project, chatSettings: chat);
      await composer.setPermissions(BridgePermissions.supervised);

      chat.value = chat.value.copyWith(toolCalls: ToolCallVisibility.hideAll);
      expect(composer.permissions.value, BridgePermissions.supervised);

      chat.value = chat.value.copyWith(
        newThreadPermissions: () => BridgePermissions.auto,
      );
      expect(composer.permissions.value, BridgePermissions.auto);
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
      await composer.setModel(choiceOf('claude-opus-5-5'));

      chat.value = chat.value.copyWith(toolCalls: ToolCallVisibility.hideAll);
      expect(composer.model.value, choiceOf('claude-opus-5-5'));

      chat.value = chat.value.copyWith(
        newThreadModel: () => choiceOf('claude-sonnet'),
      );
      expect(composer.model.value, choiceOf('claude-sonnet'));
    });

    test('clearing the model setting recomputes the host default at once, '
        'and the next thread starts with it', () async {
      final chat = ChatSettingsController(
        ChatSettings(newThreadModel: choiceOf('claude-haiku')),
      );
      final composer = await composerWith(chat);

      chat.value = chat.value.copyWith(newThreadModel: () => null);
      expect(composer.model.value, choiceOf('claude-opus-5-5'));

      await composer.newSession();
      expect(composer.model.value, choiceOf('claude-opus-5-5'));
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
              name: 'Claude',
              available: false,
              models: [modelOf('claude-haiku', 'Claude Haiku')],
            ),
            BridgeProvider(
              instance: 'other',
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
        expect(composer.model.value, expected);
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
      expect(state.session, same(studioSession));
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
        await state.addHost('ws://reconnecting.local:3774', reconnecting);
        await state.addHost('ws://elsewhere.local:3774', elsewhere);
        await state.addHost('ws://studio.local:3774', studio);
        await open();

        await state.openSource('studio-thread', environment: 'studio-env');
        await pumpEventQueue();

        expect(state.session, same(studioSession));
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

      expect(state.session, same(studioSession));
      expect(state.notice.value, isNull);
    });

    test('a citation of the open thread id from another environment opens its '
        'own thread', () async {
      project
        ..environment = 'other-env'
        ..session = FakeSession(id: 'studio-thread');
      await state.open('studio-thread', root: acmeRoot);
      await pumpEventQueue();
      final studioSession = FakeSession(id: 'studio-thread');
      final studio = FakeAgentHost(session: studioSession)
        ..environment = 'studio-env'
        ..threadList = [threadOf('studio-thread', title: 'Studio work')];
      await state.addHost('ws://studio.local:3774', studio);

      await state.openSource('studio-thread', environment: 'studio-env');
      await pumpEventQueue();

      expect(state.session, same(studioSession));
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

      expect(state.session?.id, 'thread-2');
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
      await state.open('thread-1', root: acmeRoot);
      await pumpEventQueue();
      expect(state.annotations.value, isEmpty);
    });
  });

  group('the Diff panel', () {
    test('the Uncommitted scope re-reads when the status changes', () async {
      await open();
      session.gitBackend.changes = [fileOf('a.dart')];
      await state.showTurns(const UncommittedChanges());
      expect(state.diff.changed.value?.map((file) => file.path), ['a.dart']);

      session.gitBackend.changes = [fileOf('a.dart'), fileOf('b.dart')];
      session.gitBackend.change(gitStatusOf(changes: [fileOf('b.dart')]));
      await pumpEventQueue();

      expect(state.diff.changed.value?.map((file) => file.path), [
        'a.dart',
        'b.dart',
      ]);
      session.gitBackend.patches['a.dart'] = '+uncommitted';
      expect(await state.patch('a.dart'), '+uncommitted');
    });
  });
}
