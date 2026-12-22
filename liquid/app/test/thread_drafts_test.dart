import 'dart:async';

import 'package:flutter/gestures.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/threads_section.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/rust/api/git.dart';
import 'package:liquid/src/rust/api/session.dart';
import 'package:liquid/src/workspace/media_block.dart';
import 'package:liquid/src/agent/mention_menu.dart';

import 'chat_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';

const _feedsDraft = 'Summarize the feeds.';
const _job = 'Triage new issues.';
final _newAgent = find.byKey(const Key('new-agent'));
final _back = find.byKey(const Key('new agent back'));
final _question = find.text('What should this agent do?');

void main() {
  setUp(readPlainMarkdown);

  Future<ChatBench> show(WidgetTester tester, {String? open = 'thread-1'}) =>
      showChat(
        tester,
        open: open,
        threads: [
          threadOf('thread-1', title: 'Feeds'),
          threadOf('thread-3', title: 'Ops'),
        ],
        prepare: (host) =>
            host.agentList = [agentOf('news-bot', thread: 'thread-2')],
      );

  Future<Completer<void>> createAgent(
    ChatBench chat, {
    bool gated = false,
    String? failure,
  }) async {
    await tap(chat.tester, _newAgent);
    final creating = Completer<void>();
    if (gated) chat.host.gates['agentStart'] = creating;
    if (failure != null) chat.host.failures['agentStart'] = failure;
    final started = chat.host.agentStartThreads.length;
    await chat.enter(_job);
    expect(chat.host.agentStartThreads, hasLength(started + 1));
    return creating;
  }

  Finder thread(String title) => find.text(title);

  group('a thread', () {
    testWidgets('keeps its own unsent text: another thread, a sent message and '
        'undo never bring it back elsewhere, and a remounted shell keeps it', (
      tester,
    ) async {
      final chat = await show(tester);
      await chat.type(_feedsDraft);
      await tap(tester, thread('news-bot'));
      expect(chat.draft.text, isEmpty);
      await chat.type('Ask the bot.');
      await tester.pump(const Duration(seconds: 1));
      await chat.type('');
      await tester.pump(const Duration(seconds: 1));
      await tap(tester, thread('Feeds'));
      expect(chat.draft.text, _feedsDraft);
      await tap(tester, chat.composer);
      await undo(tester);
      expect(chat.draft.text, isNot(contains('Ask the bot.')));

      await chat.type(_feedsDraft);
      await tester.pumpWidget(const SizedBox());
      await chat.show();
      expect(chat.draft.text, _feedsDraft);
      await chat.submit();
      expect(chat.actions, ['send $_feedsDraft']);
      await tap(tester, thread('news-bot'));
      await tap(tester, thread('Feeds'));
      expect(chat.draft.text, isEmpty);
    }, variant: TargetPlatformVariant.only(TargetPlatform.macOS));

    testWidgets('deleted for good takes its unsent text, failed upload and '
        'permission choice with it', (tester) async {
      final pickFiles = MediaPlatform.pickFiles;
      addTearDown(() => MediaPlatform.pickFiles = pickFiles);
      MediaPlatform.pickFiles = () async => [
        MediaSource.bytes('notes.txt', Uint8List(3)),
      ];
      final notes = find.text('notes.txt');
      for (final left in [true, false]) {
        final chat = await show(tester);
        final listed = chat.state.thread.listed!;
        chat.host.failures['upload notes.txt'] = 'the host is busy';
        await tap(tester, find.byTooltip('Attach files'));
        await chat.type(_feedsDraft);
        await chat.state.thread.setPermissions(BridgePermissions.fullAccess);
        if (left) await tap(tester, thread('Ops'));
        await chat.state.archive(listed, archived: true);
        await chat.open('thread-1');
        expect(chat.draft.text, _feedsDraft);
        expectOne(notes);
        if (left) await tap(tester, thread('Ops'));
        await chat.state.delete(listed, worktree: false);
        await chat.open('thread-1');
        expect(chat.draft.text, isEmpty);
        expectNone(notes);
        expect(
          chat.state.thread.permissions.value,
          isNot(BridgePermissions.fullAccess),
        );
      }
    });

    testWidgets('gets back the text of a send that fails after it was left or '
        'while a question replaced its composer', (tester) async {
      final chat = await show(tester);
      Future<Completer<void>> failing() async {
        final sending = chat.session.gates['send'] = Completer<void>();
        chat.session.failures['send'] = 'the host is busy';
        await chat.enter(_feedsDraft);
        return sending;
      }

      var sending = await failing();
      await tap(tester, thread('news-bot'));
      sending.complete();
      await tester.pumpAndSettle();
      expect(chat.draft.text, isEmpty);
      await tap(tester, thread('Feeds'));
      expect(chat.draft.text, _feedsDraft);

      sending = await failing();
      final request = chat.state.thread.request;
      request.value = questionsOf('q1', [questionOf('q1', 'Which feed?')]);
      await tester.pumpAndSettle();
      sending.complete();
      await tester.pumpAndSettle();
      request.value = null;
      await tester.pumpAndSettle();
      expect(chat.draft.text, _feedsDraft);
    });

    testWidgets('gets back the text of a send that could not start a new '
        'thread', (tester) async {
      final chat = await show(tester);
      await chat.type('Start fresh.');
      chat.host.openError = 'the host is busy';
      await chat.press(LogicalKeyboardKey.enter, option: true);
      expect(chat.draft.text, isEmpty);
      chat.host.openError = null;
      await chat.open('thread-1');
      expect(chat.draft.text, 'Start fresh.');
    });

    testWidgets('of the same id on two hosts keeps each host’s draft apart', (
      tester,
    ) async {
      final chat = await show(tester);
      await chat.type(_feedsDraft);
      await chat.state.addHost('remote', FakeAgentHost()..environment = 'b');
      await chat.state.openThread(
        'thread-1',
        address: 'remote',
        root: acmeRoot,
      );
      await tester.pumpAndSettle();
      expect(chat.draft.text, isEmpty);
      await chat.open('thread-1');
      expect(chat.draft.text, _feedsDraft);
    });

    testWidgets('takes a file added to chat from the Files tab', (
      tester,
    ) async {
      final chat = await show(tester);
      chat.session.files['README.md'] = '# Feeds\n';
      await chat.type('Check');
      await chat.openPanel('Files');
      await tester.tap(find.text('README.md'), buttons: kSecondaryButton);
      await tester.pumpAndSettle();
      await tap(tester, find.text('Add to chat'));
      expect(chat.draft.text, 'Check @README.md ');
    });

    testWidgets('keeps its own file matches when an earlier search answers '
        'late', (tester) async {
      final chat = await show(tester);
      Finder inMenu(String text) => find.descendant(
        of: find.byType(MentionMenu),
        matching: find.text(text),
      );
      BridgePathEntry entry(String path) =>
          BridgePathEntry(path: path, directory: false, ignored: false);
      final late = chat.git.gates['searchEntries'] = Completer<void>();
      chat.git.pathList = [entry('old.md')];
      await chat.type('@md');
      await chat.open('thread-3', chat.session);
      chat.git.pathList = [entry('new.md')];
      await chat.type('@md');
      expectOne(inMenu('new.md'));
      late.complete();
      await tester.pumpAndSettle();
      expectOne(inMenu('new.md'));
      expectNone(inMenu('old.md'));
    });

    testWidgets('finds the files of a mention typed while it still opened', (
      tester,
    ) async {
      final chat = await show(tester, open: null);
      const file = BridgePathEntry(
        path: 'new.md',
        directory: false,
        ignored: false,
      );
      chat.host.sessions['thread-1'] = FakeSession(id: 'thread-1')
        ..gitBackend.pathList = [file];
      final opening = chat.host.hold = Completer<void>();
      unawaited(chat.state.openThread('thread-1', root: acmeRoot));
      await tester.pumpAndSettle();
      await chat.type('@md');
      final found = find.descendant(
        of: find.byType(MentionMenu),
        matching: find.text('new.md'),
      );
      expectNone(found);
      opening.complete();
      await tester.pumpAndSettle();
      expectOne(found);
    });

    testWidgets('clicked while another still opens shows at once, and the '
        'earlier one never lands on it', (tester) async {
      final chat = await show(tester, open: null);
      final state = chat.state;
      chat.host.sessions['thread-1'] = FakeSession(id: 'thread-1')
        ..sessionTitle = 'Feeds late'
        ..current = snapshotOf(transcript: [reply(1, 'Late feeds reply.')]);
      chat.host.sessions['thread-2'] = FakeSession(id: 'thread-2')
        ..sessionTitle = 'news-bot'
        ..current = snapshotOf(transcript: [reply(1, 'Bot reply.')]);
      final earlier = chat.host.hold = Completer<void>();
      unawaited(state.openThread('thread-1', root: acmeRoot));
      await tester.pumpAndSettle();
      chat.host.hold = null;
      final clicked = state.openThread('thread-2', root: acmeRoot);
      expect(state.open.value.thread, 'thread-2');
      await clicked;
      earlier.complete();
      await tester.pumpAndSettle();
      expect(state.thread.session?.id, 'thread-2');
      expect(state.thread.sessionTitle.value, 'news-bot');
      expect(
        [for (final item in state.thread.items.value) item.text.value],
        ['Bot reply.'],
      );
    });

    testWidgets('that fails to open stays selected and empty, or closed when '
        'its host is unknown, and says so', (tester) async {
      final chat = await show(tester);
      final state = chat.state;
      chat.host.openError = 'the host is busy';
      await state.openThread('thread-3', root: acmeRoot);
      await tester.pumpAndSettle();
      expect(state.open.value.thread, 'thread-3');
      expect(state.thread.session, isNull);
      expect(state.thread.items.value, isEmpty);
      expect(state.notice.value?.text, contains('Could not open the thread'));

      final remote = FakeAgentHost()
        ..failures['environmentId'] = 'the host is offline';
      await expectLater(state.addHost('remote', remote), throwsA(anything));
      await state.openThread('thread-1', address: 'remote', root: acmeRoot);
      await tester.pumpAndSettle();
      expect(state.open.value.thread, 'thread-3');
      expect(state.notice.value?.text, contains('Could not open the thread:'));
    });

    testWidgets('and failed is retried by its shortcut, which leaves a thread '
        'that is open alone', (tester) async {
      final chat = await show(tester);
      final last = sidebarThreads(chat.state).last.thread.id;
      List<String> opens() => [
        for (final call in chat.host.calls)
          if (call.startsWith('open ')) call,
      ];
      chat.host.calls.clear();
      chat.host.openError = 'the host is busy';
      await chat.press(LogicalKeyboardKey.digit2);
      expect(chat.state.thread.openFailed.value, isTrue);
      chat.host.openError = null;
      await chat.press(LogicalKeyboardKey.digit2);
      expect(chat.state.thread.session?.id, last);
      await chat.press(LogicalKeyboardKey.digit2);
      expect(opens(), ['open $last', 'open $last']);
    });

    testWidgets('of an agent keeps its composer while it attaches', (
      tester,
    ) async {
      final chat = await show(tester, open: null);
      final attaching = chat.session.gates['subscribe'] = Completer<void>();
      unawaited(chat.state.openThread('thread-2', root: acmeRoot));
      await tester.pump();
      expectNone(find.textContaining('An earlier thread of news-bot'));
      expectOne(find.byType(SendButton));
      attaching.complete();
      await tester.pumpAndSettle();
    });
  });

  group('the New agent page', () {
    testWidgets('keeps its own draft, also when opened again, and is left by '
        'Escape or Back to the thread, whose draft returns', (tester) async {
      final chat = await show(tester);
      await chat.type(_feedsDraft);
      await tap(tester, _newAgent);
      expect(chat.draft.text, isEmpty);
      await chat.type(_job);
      await tap(tester, _newAgent);
      expect(chat.draft.text, _job);
      await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      await tester.pumpAndSettle();
      expectNone(_question);

      await tap(tester, _newAgent);
      await tap(tester, _back);
      expectNone(_question);
      expect(chat.host.calls.last, 'open thread-1');
      expect(chat.draft.text, _feedsDraft);
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      await tester.pumpAndSettle();
      expect(chat.actions, ['send $_feedsDraft']);
    });

    testWidgets('keeps an unsent request from the thread opened next, also '
        'while that thread is still opening', (tester) async {
      final chat = await show(tester);
      await tap(tester, _newAgent);
      await chat.type(_job);
      final opening = chat.session.gates['subscribe'] = Completer<void>();
      await tester.tap(thread('Ops'));
      await tester.pump();
      expect(chat.draft.text, isEmpty);
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      await tester.pump();
      opening.complete();
      await tester.pumpAndSettle();
      expect(chat.actions, isEmpty);
      await tap(tester, _newAgent);
      expect(chat.draft.text, _job);
    });

    testWidgets('offers jobs, and sending one opens the agent under the thread '
        'id made at the click, loading until it is created', (tester) async {
      final chat = await show(tester, open: null);
      await tap(tester, _newAgent);
      await tap(tester, find.text(_job));
      expect(chat.draft.text, _job);
      final creating = await createAgent(chat, gated: true);
      final id = chat.host.agentStartThreads.single;
      expect(id, matches(RegExp(r'^thread-[0-9a-f]{24}$')));
      expect(chat.state.open.value.thread, id);
      expectOne(chat.inHeader('New agent'));
      await tester.pump(const Duration(seconds: 1));
      expectOne(find.text('Loading…'));
      expectNone(_question);
      expect(chat.submitButton.onPressed, isNull);
      expect(chat.host.calls, isNot(contains('open $id')));

      creating.complete();
      await tester.pumpAndSettle();
      expect(chat.host.calls, contains('agent start $_job'));
      expect(chat.host.calls, contains('open $id'));
    });

    testWidgets('leaves alone what is opened while its agent is created: a '
        'thread with its draft, or a new New agent page', (tester) async {
      final chat = await show(tester);
      await chat.type(_feedsDraft);
      var creating = await createAgent(chat, gated: true);
      expect(chat.draft.text, isEmpty);
      await tap(tester, thread('Feeds'));
      creating.complete();
      await tester.pumpAndSettle();
      expect(chat.state.open.value.thread, 'thread-1');
      expect(chat.draft.text, _feedsDraft);

      creating = await createAgent(chat, gated: true);
      await tap(tester, _newAgent);
      creating.complete();
      await tester.pumpAndSettle();
      expectOne(_question);
    });

    testWidgets('gets the request of a creation that fails back, and the '
        'failed thread stays selected and empty until another is opened', (
      tester,
    ) async {
      final chat = await show(tester);
      final state = chat.state;
      await createAgent(chat, failure: 'the host is busy');
      final failed = state.thread;
      expect(state.open.value.thread, chat.host.agentStartThreads.single);
      expect(state.thread.items.value, isEmpty);
      expectNone(_question);
      expect(chat.draft.text, isEmpty);
      expect(state.notice.value?.text, contains('Could not start the agent'));
      state.newSession();
      await tester.pumpAndSettle();
      expect(state.thread, isNot(same(failed)));

      final creating = await createAgent(
        chat,
        gated: true,
        failure: 'the host is busy',
      );
      await tap(tester, thread('Feeds'));
      creating.complete();
      await tester.pumpAndSettle();
      expect(chat.draft.text, isEmpty);
      await tap(tester, _newAgent);
      expect(chat.draft.text, _job);
    });

    testWidgets('retries a failed creation under the same thread id, and opens '
        'the agent instead when the host had recorded it', (tester) async {
      for (final recorded in [false, true]) {
        final chat = await show(tester, open: null);
        await createAgent(chat, failure: 'the connection dropped');
        final id = chat.host.agentStartThreads.single;
        if (recorded) {
          chat.host.agentList = [agentOf('news-bot', thread: id)];
        }
        await tap(tester, _newAgent);
        await tap(tester, chat.composer);
        await tester.sendKeyEvent(LogicalKeyboardKey.enter);
        await tester.pumpAndSettle();
        expect(chat.host.agentStartThreads, [id, if (!recorded) id]);
        expect(chat.state.open.value.thread, id);
        expect(chat.host.calls, contains('open $id'));
        if (recorded) {
          expect(chat.state.notice.value?.text, contains('already created'));
        }
      }
    });
  });
}
