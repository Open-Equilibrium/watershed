import 'dart:async';
import 'dart:typed_data';
import 'dart:ui' show AppExitResponse;

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/draft_rows.dart';
import 'package:liquid/src/rust/api/session.dart';
import 'package:liquid/src/rust/api/thread_tools.dart';
import 'package:liquid/src/session/assistant_citation.dart';
import 'package:liquid/src/session/backend.dart';
import 'package:liquid/src/session/private_text.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/workspace/media_block.dart';

import 'chat_kit.dart';
import 'fake_backend.dart';
import 'fake_private_text.dart';
import 'focus_kit.dart';
import 'sets_kit.dart' hide runningTurn;

Finder _row(String text) => inside(find.byType(DraftRows), find.text(text));

void main() {
  late FakePrivateText store;
  setUp(() => store = FakePrivateText());

  Future<ChatBench> start(
    WidgetTester tester, {
    String root = acmeRoot,
    String? open,
    FakeSession? side,
    String? desk,
    BridgeHostSets? sets,
  }) async {
    final texts = PrivateText(() async => store);
    final bench = await showChat(
      tester,
      open: open,
      privateText: texts,
      root: root,
      threads: [
        if (open != null) threadOf(open),
        if (desk != null) threadOf('thread-2'),
        if (side != null)
          threadOf(side.id, signals: signalsOf(sideChatOf: open)),
      ],
      prepare: (host) {
        host.hostSets = sets;
        if (desk != null) {
          host.agentList = [agentOf('desk', id: desk, thread: 'thread-2')];
        }
        if (side != null) host.sessions[side.id] = side;
      },
    );
    await texts.load();
    await tester.pumpAndSettle();
    return bench;
  }

  Future<ChatBench> resumeThread(WidgetTester tester, {FakeSession? side}) =>
      start(tester, open: 'thread-1', side: side);

  Future<void> attach(ChatBench chat) async {
    await chat.state.composerDrafts.attachments.add(
      Future.value([.bytes('labels.txt', Uint8List(3))]),
      chat.state.composerEnvironment,
    );
    await chat.tester.pumpAndSettle();
  }

  for (final scenario in [
    'picked',
    'none',
    'missing',
    'unreadable',
    'damaged',
  ]) {
    testWidgets('a draft starts safely after restart with $scenario tools', (
      tester,
    ) async {
      final before = await start(tester, sets: hostSetsOf());
      await before.type('Check the budget');
      final tools = before.state.thread.tools;
      await tools.pick(scenario == 'none' ? null : hiring.id);
      if (scenario != 'none') {
        await tools.turn('playwright', server: true, on: false);
        await tools.turn('standup', server: false, on: true);
      }
      await before.state.finish();
      if (scenario == 'damaged') {
        store.changeDraft((entry) => entry['start']['tools']['servers'] = 1);
      }
      final after = await start(
        tester,
        sets: switch (scenario) {
          'missing' => hostSetsOf(sets: [everyday]),
          'unreadable' => null,
          _ => hostSetsOf(),
        },
      );
      after.host.projectList = [acmeGitProject];
      await tap(tester, _row('Check the budget'));
      await after.submit();
      final (choice, changes) = after.host.startTools.single;
      if (scenario == 'picked') {
        expect(choice.id, hiring.id);
        expect(changes.servers.single.enabled, isFalse);
        expect(changes.skills.single.name, 'standup');
      } else {
        expect(choice, noSet);
        expect(changes.servers, isEmpty);
        expect(changes.skills, isEmpty);
      }
    });
  }

  final create = find.byKey(const Key('new-agent'));
  const request = 'Summarize the feeds.';
  const update = 'Summarize only the June feeds instead.';

  Future<ChatBench> creation(
    WidgetTester tester, {
    BridgeHostSets? sets,
  }) async {
    final chat = await start(tester, sets: sets ?? hostSetsOf());
    await hoverTap(tester, create);
    return chat;
  }

  Future<String> loseReply(ChatBench chat, {bool restart = true}) async {
    chat.host.failures['agentStart'] = 'The host closed before it answered.';
    await chat.enter(request);
    if (restart) await chat.state.dispose();
    return chat.host.agentStartThreads.single;
  }

  for (final pick in ['No set', 'Hiring', 'removed']) {
    testWidgets('creation retry restores $pick after restart', (tester) async {
      final before = await creation(tester);
      await tap(tester, picker);
      await tap(tester, row(pick == 'removed' ? 'Hiring' : pick));
      final id = await loseReply(before);
      final after = await creation(
        tester,
        sets: pick == 'removed' ? hostSetsOf(sets: [everyday]) : null,
      );
      expect(after.draft.text, request);
      final chosen = choiceOfSet(pick == 'No set' ? null : hiring.id);
      expect(before.host.agentChoices.single, chosen);
      expectOne(inPicker(pick == 'Hiring' ? pick : 'No set'));
      await after.submit();
      expect(after.host.agentStartThreads, [id]);
      expect(
        after.host.agentChoices.single,
        pick == 'removed' ? noSet : chosen,
      );
    });
  }

  testWidgets('a retry waits for the current tool choice to be saved', (
    tester,
  ) async {
    await loseReply(await creation(tester));
    final chat = await creation(tester);
    final gate = store.gates['write'] = Completer<void>();
    await chat.state.thread.tools.pick(null);
    await chat.submit();
    await tester.pump(quitWait);
    expect(chat.host.agentStartThreads, isEmpty);
    await letArrive(tester, gate);
  });

  for (final check in ['save', 'unavailable', 'other host']) {
    testWidgets('edited creation survives $check', (tester) async {
      final before = await creation(tester);
      await before.state.thread.tools.pick(null);
      final id = await loseReply(before);
      var chat = await creation(tester);
      await chat.type(update);
      if (check == 'other host') {
        final remote = FakeAgentHost()..environment = 'elsewhere';
        await chat.state.addHost('remote', remote);
        await chat.state.startOn('remote');
        chat.state.chooseStartRoot(acmeRoot);
        await tester.pumpAndSettle();
        await chat.submit();
        expect(remote.agentStartThreads, isEmpty);
        expect(chat.state.notice.value?.level, NoticeLevel.warning);
        await chat.state.startOn(null);
        chat.state.chooseStartRoot(acmeRoot);
        await tester.pumpAndSettle();
      } else {
        if (check == 'unavailable') {
          chat.host.failures['agents'] = 'Unavailable';
          await chat.submit();
          expect(chat.host.agentStartThreads, isEmpty);
        }
        await chat.state.dispose();
        chat = await creation(tester);
      }
      chat.host.agentList = [agentOf('news-bot', thread: id)];
      expect(chat.draft.text, update);
      expectOne(inPicker('No set'));
      await chat.submit();
      expect(chat.host.agentStartThreads, isEmpty);
      expect(chat.state.open.value.thread, id);
      await hoverTap(tester, create);
      expect(chat.draft.text, update);
    });
  }

  testWidgets('a second submit after a lost reply checks the first start', (
    tester,
  ) async {
    final chat = await creation(tester);
    final id = await loseReply(chat, restart: false);
    chat.host.failures.clear();
    chat.host.agentList = [agentOf('news-bot', thread: id)];
    await chat.submit(update);
    expect(chat.host.agentStartThreads, [id]);
    expect(chat.state.open.value.thread, id);
    await hoverTap(tester, create);
    expect(chat.draft.text, update);
  });

  testWidgets('a pending creation blocks another start', (tester) async {
    final chat = await creation(tester);
    final gate = chat.host.gates['agentStart'] = Completer<void>();
    await chat.enter(request);
    await hoverTap(tester, create);
    await chat.submit(update);
    expect(chat.host.agentStartThreads, hasLength(1));
    await letArrive(tester, gate);
  });

  testWidgets('closing New agent returns to the same draft', (tester) async {
    final chat = await start(tester);
    await chat.type('First question');
    final draft = chat.state.newSession(fresh: true);
    await tester.pumpAndSettle();
    await chat.type('Second question');
    await hoverTap(tester, create);
    expect(chat.state.thread, isNot(same(draft)));
    await chat.type(request);
    await key(tester, .escape);
    expect(chat.state.thread, same(draft));
    expect(chat.draft.text, 'Second question');
    await hoverTap(tester, create);
    expect(chat.draft.text, request);
  });

  for (final scenario in [
    'same session',
    'restart',
    'quit during creation',
    'editing',
    'editing after restart',
  ]) {
    testWidgets('retry recorded creation after $scenario', (tester) async {
      final before = await creation(tester);
      final pending = scenario == 'quit during creation';
      if (pending) {
        before.host.gates['agentStart'] = Completer<void>();
      } else {
        before.host.failures['agentStart'] =
            'The host closed before it answered.';
      }
      await before.enter(request);
      final id = before.host.agentStartThreads.single;
      final restart = scenario != 'same session' && scenario != 'editing';
      if (restart) await before.state.dispose();
      final after = restart ? await start(tester) : before;
      if (pending) {
        await hoverTap(tester, create);
        after.host.failures['agents'] = 'Unavailable';
        await after.submit();
        expect(after.host.agentStartThreads, isEmpty);
        expect(after.state.notice.value?.level, NoticeLevel.warning);
      }
      after.host.failures.clear();
      after.host.agentList = [agentOf('news-bot', thread: id)];
      const ordinary = 'An unrelated question for a new thread';
      if (scenario == 'restart') await after.type(ordinary);
      await hoverTap(tester, create);
      expect(after.draft.text, request);
      final edited = scenario.startsWith('editing');
      if (edited) await after.type(update);
      await after.submit();
      expect(after.host.agentStartThreads, [if (!restart) id]);
      expect(after.state.open.value.thread, id);
      expect(after.draft.text, isEmpty);
      if (scenario == 'restart') {
        await tap(tester, _row(ordinary));
        expect(after.draft.text, ordinary);
      }
      await hoverTap(tester, create);
      expect(after.draft.text, edited ? update : '');
      if (scenario == 'editing') {
        await after.state.dispose();
        final fresh = await creation(tester);
        fresh.host.agentList = after.host.agentList;
        await fresh.submit();
        expect(fresh.host.calls, contains('agent start $update'));
        expect(fresh.host.agentStartThreads.single, isNot(id));
      }
    });
  }

  for (final held in [false, true]) {
    testWidgets('acknowledged creation survives a held refresh = $held', (
      tester,
    ) async {
      final before = await creation(tester);
      if (held) before.host.gates['agents'] = Completer<void>();
      await before.enter(request);
      expect(
        before.host.agentList.single.thread,
        before.host.agentStartThreads.single,
      );
      await before.state.dispose();
      final after = await start(tester);
      after.host.agentList = before.host.agentList;
      await hoverTap(tester, create);
      expect(after.draft.text, isEmpty);
    });
  }

  testWidgets('a legacy creation without a target stays a draft', (
    tester,
  ) async {
    final before = await creation(tester);
    await before.type(request);
    await before.state.dispose();
    store.changeDraft((entry) => entry['route'] = 'thread');
    final after = await creation(tester);
    await after.submit();
    expect(after.host.agentStartThreads, isEmpty);
    expect(after.draft.text, request);
    expect(after.state.notice.value?.level, NoticeLevel.warning);
    await after.type(update);
    await after.state.dispose();
    final last = await creation(tester);
    await last.submit();
    expect(last.host.agentStartThreads, isEmpty);
    expect(last.draft.text, update);
    expect(last.state.notice.value?.level, NoticeLevel.warning);
  });

  testWidgets('creation waits for a saved destination', (tester) async {
    final chat = await creation(tester);
    await chat.type(request);
    store.failures['write'] = 'disk full';
    await chat.submit();
    expect(chat.host.agentStartThreads, isEmpty);
    await hoverTap(tester, create);
    expect(chat.draft.text, request);
  });

  testWidgets('quit while checking access keeps the unsent prompt', (
    tester,
  ) async {
    final before = await resumeThread(tester);
    await attach(before);
    await before.type('Check all translations');
    expect(store.files, contains('composer-drafts'));
    before.session.gates['permissions'] = Completer<void>();
    await before.submit();
    expect(before.session.gates, isNot(contains('permissions')));
    final finish = before.state.finish();
    await tester.pump(quitWait);
    await finish;
    expect(before.session.sendIds, isEmpty);
    await before.state.dispose(finished: true);
    final after = await resumeThread(tester);
    expect(after.draft.text, 'Check all translations');
    expectOne(find.text('labels.txt'));
    expect(after.submitButton.disabledReason, isNotNull);
  });

  testWidgets(
    'retry after restart keeps the quoted instruction and message identity',
    (tester) async {
      final before = await resumeThread(tester);
      before.session.sendError = 'The host closed before it answered.';
      before.state.composerDrafts.replyTo(
        const AssistantCitation(
          environmentId: fakeEnvironment,
          threadId: 'thread-1',
          messageId: 'msg-1',
          text: 'Use the blue version',
          start: 0,
          end: 20,
          prefix: '',
          suffix: '',
        ),
      );
      await before.submit('Publish this');
      await before.state.dispose();
      final after = await resumeThread(tester);
      expect(after.draft.text, 'Publish this');
      await after.submit();
      expect(
        (after.actions.single, after.session.sendIds.single),
        (before.actions.single, before.session.sendIds.single),
      );
    },
  );

  testWidgets('restart keeps the next draft separate from an unanswered send', (
    tester,
  ) async {
    final before = await resumeThread(tester);
    before.session.gates['send'] = Completer<void>();
    await before.submit('Check formatting');
    final id = before.session.sendIds.single;
    await before.type('Next task');
    await before.state.dispose();
    final after = await resumeThread(tester);
    expect(after.draft.text, 'Next task');
    await after.submit();
    expect(after.actions.single, 'send Next task');
    await tap(tester, find.byTooltip('Edit in the composer'));
    expect(after.draft.text, 'Check formatting');
    await after.submit();
    expect(after.session.sendIds.last, id);
    await after.state.finish();
    expect((await resumeThread(tester)).draft.text, isEmpty);
  });

  testWidgets('a replacement file cannot confirm a side chat after restart', (
    tester,
  ) async {
    final before = await resumeThread(tester);
    await attach(before);
    before.session.asideError = 'The host closed before it answered.';
    await before.enter('/side Publish');
    final side = FakeSession(id: before.session.sideChats.single)
      ..turnList = [runningTurn(1, prompt: 'Publish')];
    await before.state.dispose();
    final after = await resumeThread(tester, side: side);
    final files = after.state.composerDrafts.attachments;
    expect(files.lost, isTrue);
    await files.remove(files.items.single.key);
    await attach(after);
    await after.submit();
    expect(after.draft.text, '/side Publish');
    expect(files.ready.single.name, 'labels.txt');
    expect(side.sendIds, isEmpty);
    expect(after.session.sideChats, isEmpty);
    expect(after.state.notice.value, isNotNull);
  });

  Future<ChatBench> desk(WidgetTester tester, [String id = 'agent-desk']) =>
      start(tester, open: 'thread-1', desk: id);

  testWidgets('a late ordinary draft is still unsent after two quits', (
    tester,
  ) async {
    final before = await desk(tester);
    await before.type('@desk Review');
    await before.state.dispose();
    final texts = PrivateText(() async => store);
    final busy = await showChat(tester, privateText: texts);
    await busy.type('Parent only');
    await texts.load();
    await tester.pumpAndSettle();
    await busy.submit();
    expect(busy.actions, ['send Parent only']);
    await busy.state.dispose();
    final next = await desk(tester);
    await next.state.dispose();
    final last = await desk(tester);
    await last.submit();
    expect(
      last.host.calls,
      contains('agent mention agent-desk thread-1 Review'),
    );
    expect(last.actions, isEmpty);
  });

  testWidgets('a mention waits for a saved recipient and retry warning', (
    tester,
  ) async {
    final chat = await desk(tester);
    await chat.type('@desk Review');
    store.failures['write'] = 'disk full';
    await chat.submit();
    expect(
      chat.host.calls.where((line) => line.startsWith('agent mention')),
      isEmpty,
    );
    expect(chat.draft.text, '@desk Review');
    store.failures.clear();
    await chat.submit();
    expect(
      chat.host.calls,
      contains('agent mention agent-desk thread-1 Review'),
    );
  });

  testWidgets('identical mentions keep the recipient of each draft', (
    tester,
  ) async {
    final before = await desk(tester, 'previous');
    before.session.gates['permissions'] = Completer<void>();
    await before.enter('@desk Status');
    await before.state.dispose();

    final texts = PrivateText(() async => store);
    final after = await showChat(
      tester,
      privateText: texts,
      prepare: (host) {
        host.agentList = [
          agentOf('desk', id: 'today', thread: 'thread-2'),
          agentOf('former', id: 'previous', thread: 'thread-3'),
        ];
      },
    );
    await after.type('@desk Status');
    await texts.load();
    await tester.pumpAndSettle();
    await after.submit();
    final mentions = after.host.calls.where(
      (line) => line.startsWith('agent mention'),
    );
    expect(mentions, ['agent mention today thread-1 Status']);
    await tap(tester, find.byTooltip('Edit in the composer'));
    await after.submit();
    expect(mentions.last, 'agent mention previous thread-1 Status');
  });

  testWidgets('a replacement agent cannot take a waiting mention', (
    tester,
  ) async {
    final before = await desk(tester);
    before.session.gates['permissions'] = Completer<void>();
    await before.enter('@desk Confidential');
    await before.type('Other');
    await before.state.dispose();
    final after = await desk(tester, 'replacement');
    await after.submit();
    await tap(tester, find.byTooltip('Edit in the composer'));
    await after.submit();
    expect(after.draft.text, '@desk Confidential');
    expect(after.actions, ['send Other']);
    expect(
      after.host.calls.where((line) => line.startsWith('agent mention')),
      isEmpty,
    );
    expect(after.state.notice.value, isNotNull);
  });

  testWidgets('a normal retry stays in the thread when an agent appears', (
    tester,
  ) async {
    final before = await resumeThread(tester);
    before.session.sendError = 'closed before it answered';
    await before.submit('@desk Review');
    await before.state.dispose();
    final after = await desk(tester);
    await after.submit();
    expect(after.session.sendIds.single, before.session.sendIds.single);
    expect(after.actions, ['send @desk Review']);
  });

  Future<void> leaveUnsaved(SessionState state) async {
    expect(state.mayLeaveDrafts(() {}, 'Leave'), isFalse);
    state.notice.value!.open!();
    await state.dispose();
  }

  testWidgets(
    'an acknowledged mention left on disk needs a deliberate resend',
    (tester) async {
      final before = await desk(tester);
      store.failures['remove'] = 'read only';
      await before.enter('@desk Ship it');
      await leaveUnsaved(before.state);
      store.failures.clear();
      final after = await desk(tester);
      await after.submit();
      expect(after.draft.text, '@desk Ship it');
      expect(after.state.notice.value, isNotNull);
      final calls = after.host.calls.where(
        (line) => line.startsWith('agent mention'),
      );
      expect(calls, isEmpty);
      await after.submit();
      expect(calls, ['agent mention agent-desk thread-1 Ship it']);
    },
  );

  testWidgets('a confirmed mention stays sent while the list refreshes', (
    tester,
  ) async {
    final before = await desk(tester);
    before.host.gates['agentMentions'] = Completer<void>();
    await before.enter('@desk Publish the report');
    expect(
      before.host.calls,
      contains('agent mention agent-desk thread-1 Publish the report'),
    );
    await before.state.dispose();
    expect((await resumeThread(tester)).draft.text, isEmpty);
  });

  testWidgets('New agent keeps the chosen project and tools before submit', (
    tester,
  ) async {
    final before = await creation(tester);
    await before.state.thread.tools.pick(null);
    await before.type(request);
    await before.state.dispose();
    final after = await start(tester, root: '/work/web', sets: hostSetsOf());
    await hoverTap(tester, create);
    expect(after.draft.text, request);
    expect(after.state.thread.startRoot.value, acmeRoot);
    expectOne(inPicker('No set'));
    await after.submit();
    expect(after.host.agentStartThreads, isEmpty);
  });

  testWidgets('typing after a lost creation reply keeps both drafts', (
    tester,
  ) async {
    final before = await creation(tester);
    final id = await loseReply(before, restart: false);
    await before.type(update);
    await before.state.dispose();
    final after = await creation(tester);
    expect(after.draft.text, update);
    expect(after.state.composerDrafts.waiting.single.text, request);
    after.host.agentList = [agentOf('news-bot', thread: id)];
    await after.submit();
    await hoverTap(tester, create);
    expect(after.draft.text, update);
    expect(after.state.composerDrafts.waiting, isEmpty);
  });

  testWidgets('Leave for an older refusal cannot discard a new edit', (
    tester,
  ) async {
    final chat = await resumeThread(tester);
    await chat.type('first version');
    store.failures['write'] = 'disk full';
    await chat.type('second version');
    final quit = tester.binding.handleRequestAppExit();
    await tester.pumpAndSettle();
    await tester.pump(quitWait);
    expect(await quit, AppExitResponse.cancel);
    expectOne(find.text('Leave without saving'));
    await chat.type('the latest version');
    store.failures.clear();
    await tap(tester, find.text('Leave without saving'));
    await tester.pumpAndSettle();
    final close = tester.binding.handleRequestAppExit();
    await tester.pumpAndSettle();
    await tester.pump(quitWait);
    expect(await close, AppExitResponse.exit);
    final after = await resumeThread(tester);
    expect(after.draft.text, 'the latest version');
  });

  testWidgets('retry after failed save keeps the explicit set', (tester) async {
    final before = await creation(tester);
    await before.state.thread.tools.pick(null);
    await loseReply(before);
    final chat = await creation(tester);
    expectOne(inPicker('No set'));
    store.failures['write'] = 'full';
    await chat.submit();
    expect(chat.host.agentStartThreads, isEmpty);
    store.failures.clear();
    await hoverTap(tester, create);
    expect(chat.draft.text, request);
    await chat.submit();
    expect(chat.host.agentChoices.single.kind, noSet.kind);
  });

  testWidgets('editing after a refused start survives restart', (tester) async {
    final before = await creation(tester);
    await before.type(request);
    store.failures['write'] = 'disk full';
    await before.submit();
    expect(before.host.agentStartThreads, isEmpty);
    store.failures.clear();
    await before.type(update);
    expect(before.draft.text, update);
    await before.state.dispose();
    final after = await creation(tester);
    final visible = [
      after.draft.text,
      for (final m in after.state.composerDrafts.waiting) m.text,
      for (final d in after.state.unsentDrafts) d.preview.text,
    ];
    expect(
      visible,
      contains(update),
      reason: 'Accessible drafts after restart',
    );
  });

  testWidgets('a failed save cannot reroute a thread retry', (tester) async {
    final before = await resumeThread(tester);
    await before.type('@desk Review');
    store.failures['write'] = 'disk full';
    before.session.sendError = 'The host closed before it answered.';
    await before.submit();
    expect(before.actions, ['send @desk Review']);
    final id = before.session.sendIds.single;
    await leaveUnsaved(before.state);
    store.failures.clear();
    final after = await desk(tester);
    expect(after.draft.text, '@desk Review');
    await after.submit();
    expect(
      after.host.calls.where((line) => line.startsWith('agent mention')),
      isEmpty,
    );
    expect(after.session.sendIds.single, id);
  });

  testWidgets('a failed save still sends once with the draft’s original ID', (
    tester,
  ) async {
    final before = await resumeThread(tester);
    await before.type('Ship it');
    store.failures['write'] = 'disk full';
    before.session.sendError = 'The host closed before it answered.';
    await before.submit();
    final id = before.session.sendIds.single;
    await leaveUnsaved(before.state);
    store.failures.clear();
    final after = await resumeThread(tester);
    expect(after.draft.text, 'Ship it');
    await after.submit();
    expect(after.session.sendIds.single, id);
  });

  testWidgets('retry an empty side chat after restart', (tester) async {
    final before = await resumeThread(tester);
    before.session.asideError = 'The host closed before it answered.';
    await before.submit('/side Find the cause');
    final id = before.session.sideChats.single;
    final original = before.host.sessions[id]!.sendIds.single;
    await before.state.dispose();
    final side = FakeSession(id: id);
    final after = await resumeThread(tester, side: side);
    await after.submit();
    expect(after.session.sideChats, isEmpty);
    expect(side.sendIds.single, isNotNull);
    expect(side.sendIds.single, original);
  });

  testWidgets('quit cancels a start waiting for project verification', (
    tester,
  ) async {
    final first = await start(tester);
    await first.type('Pending');
    await first.state.finish();
    final next = await start(tester, root: '/work/web');
    next.host.projectList = [acmeGitProject];
    await tap(tester, _row('Pending'));
    final check = next.host.gates['hostProjects'] = Completer<void>();
    await next.submit();
    expect(next.host.gates, isNot(contains('hostProjects')));
    AppExitResponse? exit;
    unawaited(
      tester.binding.handleRequestAppExit().then((result) => exit = result),
    );
    await answer(tester, 'Quit', () => exit != null, render: false);
    expect(exit, AppExitResponse.exit);
    await start(tester, root: '/work/web');
    expectOne(_row('Pending'));
    check.complete();
    await tester.pumpAndSettle();
    expect(next.host.startThreads, isEmpty);
  });

  testWidgets(
    'a confirmed start is no longer a draft while the chat connects',
    (tester) async {
      final before = await start(tester);
      before.host.session.gates['subscribe'] = Completer<void>();
      await before.submit('Write release notes');
      final id = before.host.startThreads.single;
      await before.state.finish();
      final after = await start(tester);
      await after.open(id);
      expect(after.draft.text, isEmpty);
    },
  );

  testWidgets('pending verification never downgrades a new worktree', (
    tester,
  ) async {
    final first = await start(tester);
    first.host.gitBackend.refList.clear();
    first.state.chooseStartRoot(acmeRoot);
    await first.type('Isolate');
    expect(first.state.thread.base.value, isNull);
    await first.state.finish();
    final next = await start(tester, root: '/work/web');
    next.host.projectList = [acmeGitProject];
    final wait = next.host.gates['hostProjects'] = Completer<void>();
    await tap(tester, _row('Isolate'));
    await next.enter('Isolate');
    expect(next.host.startRoots, isEmpty);
    expect(next.draft.text, 'Isolate');
    await letArrive(tester, wait);
    await next.submit();
    expect(next.host.calls, contains(contains('base=main')));
  });

  testWidgets('background replacement keeps the saved project check', (
    tester,
  ) async {
    final first = await start(tester);
    await first.type('Background');
    await first.state.finish();
    final next = await start(tester, root: '/work/web');
    next.host.projectList = [acmeGitProject];
    await tap(tester, _row('Background'));
    next.host.gitRoots.clear();
    next.host.projectList = [];
    final wait = next.host.gates['hostProjects'] = Completer<void>();
    await tap(tester, next.composer);
    await next.press(.enter);
    expect(next.draft.text, isEmpty);
    await letArrive(tester, wait);
    await next.submit('Another message');
    expect(next.host.gitRoots, isNot(contains(acmeRoot)));
    expect(next.host.startRoots, isEmpty);
    expect(next.draft.text, 'Another message');
  });

  testWidgets('opening a restored draft never opens a missing host project', (
    tester,
  ) async {
    final first = await start(tester);
    await first.type('Old project');
    await first.state.finish();
    final after = await start(tester, root: '/work/web');
    await tap(tester, _row('Old project'));
    expect(after.host.gitRoots, isNot(contains(acmeRoot)));
    await after.submit();
    expect(after.host.startRoots, isEmpty);
  });

  testWidgets('a removed project requires a choice for background drafts', (
    tester,
  ) async {
    final chat = await start(tester);
    chat.host.projectList = [acmeGitProject];
    await chat.state.addProject(acmeRoot);
    await chat.type('Earlier work');
    chat.state.newSession(fresh: true);
    await tester.pumpAndSettle();
    await chat.type('Other work');
    await chat.state.removeProject(acmeRoot);
    await tester.pumpAndSettle();
    await tap(tester, _row('Earlier work'));
    await chat.submit();
    expect(chat.host.startRoots, isEmpty);
    expect(chat.draft.text, 'Earlier work');
  });

  for (final inner in [null, fakeEnvironment]) {
    testWidgets('remote draft cannot fall back to local host ($inner)', (
      tester,
    ) async {
      final chat = await start(tester);
      await chat.state.addHost(
        'remote',
        FakeAgentHost()..environment = 'elsewhere',
      );
      await chat.state.startOn('remote');
      chat.state.chooseStartRoot(acmeRoot);
      await tester.pumpAndSettle();
      chat.state.thread.newWorktree.value = false;
      await chat.type('Remote only');
      await chat.state.finish();
      store.changeDraft((entry) {
        expect(entry['environment'], 'elsewhere');
        entry['start']['address'] = null;
        entry['start']['environment'] = inner;
      });
      final after = await start(tester);
      after.host.projectList = [acmeGitProject];
      await tap(tester, _row('Remote only'));
      await after.submit();
      expect(after.host.startRoots, isEmpty);
      expect(after.draft.text, 'Remote only');
    });
  }

  testWidgets('an explicit model survives restart despite a fallback', (
    tester,
  ) async {
    final chat = await start(tester);
    await chat.type('Model choice');
    await chat.state.thread.setModel(choiceOf('claude-opus-5-5'));
    await chat.state.finish();
    final after = await start(tester);
    after.host
      ..projectList = [acmeGitProject]
      ..fallbackFor = (_, _) => BridgeModelFallback(
        choice: choiceOf('claude-sonnet'),
        provider: 'Claude',
      );
    await tap(tester, _row('Model choice'));
    await after.submit();
    expect(
      after.host.calls,
      contains(startsWith('start Model choice claude-opus-5-5 ')),
    );
  });

  testWidgets('a later checkout choice survives restart with the draft', (
    tester,
  ) async {
    final before = await start(tester);
    before.state.thread
      ..newWorktree.value = false
      ..base.value = 'release'
      ..model.value = choiceOf('custom');
    await before.type('Work on this checkout');
    await tester.pumpAndSettle();
    before.state.thread.newWorktree.value = true;
    await tester.pumpAndSettle();
    await before.state.finish();
    final after = await start(tester);
    await tap(tester, _row('Work on this checkout'));
    expect(after.draft.text, 'Work on this checkout');
    expect(after.state.thread.newWorktree.value, isTrue);
    expect(after.state.thread.base.value, 'release');
    expect(after.state.thread.wantedModel?.model, 'custom');
    await after.submit();
    expect(after.host.startRoots, isEmpty);
    expect(after.draft.text, 'Work on this checkout');
    after.state.chooseStartRoot('/work/web');
    await tester.pumpAndSettle();
    await after.submit();
    expect(after.host.startRoots, ['/work/web']);
    await tester.pumpAndSettle();
  });

  Future<ChatBench> showDrafts(WidgetTester tester) async {
    final bench = await showChat(
      tester,
      open: null,
      size: const Size(1200, 800),
      threads: [threadOf('one', title: 'Fix login')],
    );
    await bench.type('Plan the release\nwith all steps');
    bench.state.newSession(start: (address: null, root: '/work/web'));
    await tester.pumpAndSettle();
    await bench.type('Build the page');
    await bench.open('one');
    return bench;
  }

  testWidgets('erasing a reopened draft releases its shortcut', (tester) async {
    final chat = await showDrafts(tester);
    await tap(tester, _row('Build the page'));
    await chat.type('');
    await chat.press(.digit1);
    expect(chat.draft.text, startsWith('Plan the release'));
  });

  testWidgets('review removing an alias after restart while original offline', (
    tester,
  ) async {
    final store = FakePrivateText();
    final texts = PrivateText(() async => store);
    final chat = await showChat(
      tester,
      open: null,
      privateText: texts,
      prepare: (host) => host.environment = 'local',
    );
    await texts.load();
    await chat.state.addHost('original', FakeAgentHost());
    await chat.state.openThread(
      'thread-1',
      address: 'original',
      root: acmeRoot,
    );
    await tester.pumpAndSettle();
    await chat.type('Only here');
    chat.state.newSession(start: (address: 'original', root: acmeRoot));
    await tester.pumpAndSettle();
    await chat.type('other draft');
    await chat.state.finish();
    final after = PrivateText(() async => store);
    final next = await showChat(
      tester,
      open: null,
      privateText: after,
      prepare: (host) => host.environment = 'local',
    );
    next.state.failHost('original', 'offline');
    await after.load();
    await next.state.addHost('another', FakeAgentHost());
    await next.state.removeHost('another');
    await tester.pumpAndSettle();
    await next.state.addHost('original', FakeAgentHost());
    await next.state.openThread(
      'thread-1',
      address: 'original',
      root: acmeRoot,
    );
    await tester.pumpAndSettle();
    expect(next.draft.text, 'Only here');
  });

  testWidgets('unsent drafts are listed above the threads and open again', (
    tester,
  ) async {
    final bench = await showDrafts(tester);
    expectOne(_row('Plan the release'));
    expectOne(_row('acme-api'));
    expectOne(_row('web'));
    expect(
      tester.getTopLeft(_row('Build the page')).dy,
      lessThan(tester.getTopLeft(_row('Plan the release')).dy),
    );

    await tap(tester, _row('Plan the release'));
    expect(bench.draft.text, 'Plan the release\nwith all steps');
    expectOne(_row('Plan the release'));
    await bench.type('Plan it all');
    expectOne(_row('Plan the release'));

    await bench.press(.digit1);
    expect(bench.draft.text, 'Build the page');
    await bench.press(.digit3);
    expect(bench.host.calls.last, 'open one');
    expectOne(_row('Plan it all'));
  });

  testWidgets('unsent text of drafts and threads comes back after a restart, '
      'without its files', (tester) async {
    final pickFiles = MediaPlatform.pickFiles;
    addTearDown(() => MediaPlatform.pickFiles = pickFiles);
    MediaPlatform.pickFiles = () async => [.bytes('notes.txt', Uint8List(3))];
    final store = FakePrivateText();
    Future<ChatBench> start() async {
      final texts = PrivateText(() async => store);
      final bench = await showChat(
        tester,
        open: null,
        threads: [threadOf('one', title: 'Fix login')],
        privateText: texts,
      );
      unawaited(texts.load());
      await tester.pumpAndSettle();
      return bench;
    }

    final before = await start();
    await before.type('Plan the release');
    await before.attachFiles();
    await before.open('one');
    before.session.sendError = 'The host closed before it answered.';
    await before.submit('Then test it');
    await before.state.finish();

    final after = await start();
    await after.open('one');
    expect(after.draft.text, 'Then test it');
    await after.type('Changed');
    await after.type('Then test it');
    await after.submit();
    expect(after.session.sendIds.single, before.session.sendIds.single);
    await tap(tester, _row('Plan the release'));
    expect(after.draft.text, 'Plan the release');
    expectOne(find.text('notes.txt'));
    expect(after.state.composerDrafts.attachments.lost, isTrue);
    expect(after.submitButton.disabledReason, isNotNull);
  });

  testWidgets('removing a host clears its saved thread text', (tester) async {
    final store = FakePrivateText();
    final texts = PrivateText(() async => store);
    final chat = await showChat(tester, privateText: texts);
    await texts.load();
    await chat.type('Only here');
    String saved() =>
        String.fromCharCodes(store.files['composer-drafts'] ?? []);
    expect(saved(), contains('Only here'));
    await chat.state.addHost('another', FakeAgentHost());
    chat.state.failHost(null, 'offline');
    await chat.state.removeHost('another');
    await tester.pumpAndSettle();
    expect(saved(), contains('Only here'));
    await chat.state.removeHost(null);
    await tester.pumpAndSettle();
    expect(saved(), isNot(contains('Only here')));
    await chat.state.addHost(null, FakeAgentHost());
    await chat.open('thread-1');
    await chat.type('After adding it back');
    expect(saved(), contains('After adding it back'));
  });

  testWidgets('a stashed prompt leaves the open draft without a row', (
    tester,
  ) async {
    final bench = await showDrafts(tester);
    await tap(tester, _row('Build the page'));
    await bench.press(.keyS);
    expect(bench.draft.text, isEmpty);
    expectNone(_row('Build the page'));
    expectOne(_row('Plan the release'));

    await bench.press(.keyS);
    expect(bench.draft.text, 'Build the page');
    await bench.open('one');
    expectOne(_row('Build the page'));
  });

  testWidgets('a thread reference alone can be discarded and restored', (
    tester,
  ) async {
    final chat = await start(tester);
    final refs = chat.state.thread.intent.threads;
    refs.value = const [
      BridgeThreadReference(
        environment: fakeEnvironment,
        thread: 'thread-2',
        title: 'Side conversation',
      ),
    ];
    chat.state.newSession(fresh: true);
    await tester.pumpAndSettle();
    await hoverTap(tester, find.byTooltip('Discard draft'));
    expect(refs.value, isEmpty);
    await tap(tester, find.byKey(const Key('status undo')));
    expect(refs.value.single.thread, 'thread-2');
  });

  testWidgets('a discarded draft comes back with undo unless a new one was '
      'written in its place', (tester) async {
    final bench = await showDrafts(tester);
    final row = find.ancestor(
      of: _row('Build the page'),
      matching: find.byWidgetPredicate(
        (widget) => '${widget.key}'.contains('draft-thread-'),
      ),
    );
    final discard = inside(row, find.byTooltip('Discard draft'));
    await hoverTap(tester, discard);
    expectNone(_row('Build the page'));
    expectOne(find.text('Discarded 1 draft'));
    await tap(tester, find.byKey(const Key('status undo')));
    expectOne(_row('Build the page'));

    await tap(tester, _row('Build the page'));
    await hoverTap(tester, discard);
    expect(bench.draft.text, isEmpty);
    await bench.type('Something else');
    await tap(tester, find.byKey(const Key('status undo')));
    expect(bench.draft.text, 'Something else');
    expectOne(mentioning(['restore draft', 'new content']));
  });
}
