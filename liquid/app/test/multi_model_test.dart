import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/permissions_menu.dart';
import 'package:liquid/src/rust/api/session.dart';
import 'package:liquid/src/session/private_text.dart';
import 'package:liquid/src/session/session_state.dart';

import 'chat_kit.dart';
import 'fake_backend.dart';
import 'fake_private_text.dart';
import 'focus_kit.dart';
import 'messages_issues_test.dart' show detailOf, issueOf;
import 'sets_kit.dart' show hostSetsOf;

const _opus = Key('model claudeAgent claude-opus-5-5');
const _sonnet = Key('model claudeAgent claude-sonnet-5-5');
const _codex = Key('model codex gpt-6');
const _ownWorktrees = 'Each model starts in its own worktree.';
const _reference = BridgeThreadReference(
  environment: 'local',
  thread: 'thread-2',
  title: 'Side chat',
);

const _comment = BridgeReviewComment(
  sectionId: 'turn:1',
  sectionTitle: 'Turn 1',
  filePath: 'src/app.rs',
  startIndex: 0,
  endIndex: 0,
  rangeLabel: '+1',
  text: 'Rename this.',
  diff: '+a',
  fenceLanguage: 'diff',
);

void main() {
  late FakeAgentHost host;

  Future<ChatBench> show(
    WidgetTester tester, {
    bool repository = true,
    PrivateText? texts,
  }) => showChat(
    tester,
    open: null,
    privateText: texts,
    prepare: (shown) {
      host = shown
        ..hostSets = hostSetsOf()
        ..providerList = [
          providerOf(
            models: [
              modelOf('claude-opus-5-5', 'Claude Opus 5.5'),
              modelOf('claude-sonnet-5-5', 'Claude Sonnet 5.5'),
            ],
          ),
          providerOf(
            instance: 'codex',
            name: 'Codex',
            models: [modelOf('gpt-6', 'GPT-6')],
          ),
        ]
        ..gitBackend.current = gitStatusOf(repository: repository)
        ..gitBackend.refList.add(refOf('develop'));
    },
  );

  Finder chip(String label) =>
      find.ancestor(of: find.text(label), matching: find.byType(StartChip));

  Future<void> shiftTap(WidgetTester tester, Key row) async {
    await tester.sendKeyDownEvent(.shiftLeft);
    await tap(tester, find.byKey(row));
    await tester.sendKeyUpEvent(.shiftLeft);
    await tester.pumpAndSettle();
  }

  Future<void> choose(WidgetTester tester, List<Key> rows) async {
    await tap(tester, chip('Claude Opus 5.5'));
    for (final row in rows) {
      if (row == _codex) await tap(tester, find.byTooltip('Codex'));
      await shiftTap(tester, row);
    }
    await tester.sendKeyEvent(.escape);
    await tester.pumpAndSettle();
  }

  Future<void> attach(WidgetTester tester, ChatBench chat) async {
    await chat.state.composerDrafts.attachments.add(
      Future.value([.bytes('log.txt', Uint8List(3))]),
      chat.state.composerEnvironment,
    );
    await tester.pumpAndSettle();
  }

  Iterable<String> starts() =>
      host.calls.where((call) => call.startsWith('start '));

  String startOf(String text, String model, {String base = 'main'}) =>
      'start $text $model base=$base worktree=null fullAccess';

  testWidgets('options changed with several models chosen belong to the first '
      'one and leave the others', (tester) async {
    final chat = await show(tester);
    await choose(tester, [_sonnet]);
    final thread = chat.state.thread;
    final high = BridgeModelChoice(
      instance: 'claudeAgent',
      model: 'claude-opus-5-5',
      optionIds: const ['effort'],
      values: const ['high'],
    );
    await thread.setModel(high);
    expect(thread.models.value, hasLength(2));
    expect(thread.models.value!.first, high);
    expect(thread.model.value, high);
  });

  testWidgets('one prompt with its files starts a thread per model with the '
      'same access, and the models stay chosen', (tester) async {
    final chat = await show(tester);
    await choose(tester, [_sonnet, _codex]);
    await attach(tester, chat);
    await chat.submit('Fix login');
    expect(starts(), hasLength(3));
    expect(starts().every((call) => call.contains('fullAccess')), isTrue);
    expect(starts().every((call) => call.contains('att-1')), isTrue);
    expect(host.startThreads.toSet(), hasLength(3));
    expect(chat.draft.text, isEmpty);
    expect(chat.state.composerDrafts.attachments.items, isEmpty);
    expectOne(find.text('Started 3 threads in background'));
    expect(chat.state.thread.draft, isTrue);
    expectOne(chip('Claude Opus 5.5, Claude Sonnet 5.5, 1 more'));
    final issue = issueOf(number: 97, title: 'CSV export breaks on commas');
    host.gitBackend.issueDetails[issue.reference.key] = detailOf(
      summary: issue,
    );
    await chat.state.thread.pickIssue(issue);
    await chat.submit('Fix it');
    expect(host.startThreads, hasLength(6));
    for (final thread in host.startThreads.skip(3)) {
      expect(host.calls, anyElement(startsWith('link $thread ')));
    }
  });

  testWidgets('a model that could not start stays chosen with the prompt and '
      'its files, and only it starts again', (tester) async {
    final chat = await show(tester);
    await choose(tester, [_sonnet]);
    host.fallbackFor = (_, _) =>
        BridgeModelFallback(choice: choiceOf('gpt-6'), provider: 'Claude');
    await chat.state.loadStart();
    await tester.pumpAndSettle();
    final thread = chat.state.thread;
    expect(thread.model.value!.model, 'claude-opus-5-5');
    thread.starting.addListener(() {
      if (thread.starting.value) {
        thread.models.value = [...?thread.models.value];
      }
    });
    await attach(tester, chat);
    host.failures['start'] = 'the host is busy';
    await chat.submit('Fix login');
    expectOne(mentioning(['Claude Opus 5.5', 'host is busy']));
    expect(
      chat.state.notices.value.map((notice) => notice.text),
      contains('Started 1 thread in background'),
    );
    expect(chat.draft.text, 'Fix login');
    expect(chat.state.composerDrafts.attachments.items, hasLength(1));
    expectOne(chip('Claude Opus 5.5'));
    expectOne(find.byTooltip(_ownWorktrees));

    host.calls.clear();
    await chat.press(.enter);
    expect(starts(), hasLength(1));
    expect(starts().single, contains('claude-opus-5-5 base=main'));
    expect(chat.draft.text, isEmpty);
  });

  testWidgets('uploads a started thread holds are kept when their chip is '
      'removed', (tester) async {
    final chat = await show(tester);
    await choose(tester, [_sonnet]);
    await attach(tester, chat);
    host.failures['start'] = 'the host is busy';
    await chat.submit('Fix login');
    final files = chat.state.composerDrafts.attachments;
    await files.remove(files.items.single.key);
    await tester.pumpAndSettle();
    expect(host.discarded, isEmpty);
  });

  testWidgets('a start whose answer got lost is looked up and never sent '
      'twice', (tester) async {
    final chat = await show(tester);
    await choose(tester, [_sonnet]);
    host.session.turnList = [turnOf(1)];
    final lost = host.gates['start'] = Completer<void>();
    await chat.type('Fix login');
    await tester.sendKeyEvent(.enter);
    await tester.pump();
    host.threadList = [threadOf(host.startThreads.first)];
    host.failures['start'] = 'connection lost';
    lost.complete();
    await tester.pumpAndSettle();
    expectOne(find.text('Started 2 threads in background'));
    expect(starts(), hasLength(2));
    expect(chat.draft.text, isEmpty);
  });

  BridgeModelChoice opusAt(String effort) => BridgeModelChoice(
    instance: 'claudeAgent',
    model: 'claude-opus-5-5',
    optionIds: const ['effort'],
    values: [effort],
  );

  Future<String> loseOpus(WidgetTester tester, ChatBench chat) async {
    await choose(tester, [_sonnet]);
    host.failures['start'] = 'connection lost';
    host.failures['threads'] = 'connection lost';
    await chat.submit('Fix login');
    expect(chat.draft.text, 'Fix login');
    expect(starts(), hasLength(2));
    return host.startThreads.first;
  }

  Future<ChatBench> restart(WidgetTester tester, FakePrivateText store) async {
    final texts = PrivateText(() async => store);
    final chat = await show(tester, texts: texts);
    await texts.load();
    await tester.pumpAndSettle();
    return chat;
  }

  testWidgets('a multi-model send waits for recoverable targets', (
    tester,
  ) async {
    final store = FakePrivateText();
    final chat = await restart(tester, store);
    await choose(tester, [_sonnet]);
    store.failures['write'] = 'disk full';
    await chat.submit('First draft');
    expect(host.startThreads, isEmpty);
    expect(chat.draft.text, 'First draft');
    store.failures.clear();
    await chat.submit();
    expect(host.startThreads, hasLength(2));
  });

  testWidgets('a stalled save cannot start the same models twice', (
    tester,
  ) async {
    final store = FakePrivateText();
    final first = await restart(tester, store);
    await choose(tester, [_sonnet]);
    await first.submit('Earlier task');
    final prior = [...host.startThreads];
    expect(prior, hasLength(2));
    await first.type('Build release');
    store.gates['write'] = Completer<void>();
    host.gates['start'] = Completer<void>();
    await first.submit();
    await tester.pump(quitWait);
    final earlier = host.startThreads.skip(2).toList();
    expect(earlier.where(prior.contains), isEmpty);
    expect(earlier, hasLength(2));
    final done = first.state.finish();
    await tester.pump(quitWait);
    var left = false;
    expect(first.state.mayLeaveDrafts(() => left = true, 'Leave'), isFalse);
    first.state.notice.value!.open!();
    expect(left, isTrue);
    await done;
    await first.state.dispose(finished: true);
    store.gates.remove('write');
    final after = await restart(tester, store);
    host.projectList = [acmeGitProject];
    host.threadList = [for (final id in earlier) threadOf(id)];
    host.session.turnList = [turnOf(1)];
    await tap(tester, find.text('Build release'));
    await after.submit();
    expect(host.startThreads, isEmpty);
    await after.submit();
    expect(host.startThreads, isEmpty);
  });

  testWidgets('quitting during a multi-model start keeps both targets', (
    tester,
  ) async {
    final store = FakePrivateText();
    final first = await restart(tester, store);
    await choose(tester, [_sonnet]);
    host.gates['start'] = Completer<void>();
    await first.submit('Fix login');
    final targets = host.startThreads;
    expect(targets, hasLength(2));
    first.state.newSession(fresh: true);
    await tester.pumpAndSettle();
    await first.type('Next task');
    await first.state.finish();
    final next = await restart(tester, store);
    host.projectList = [acmeGitProject];
    host.threadList = [threadOf(targets.last)];
    host.session.turnList = [turnOf(1)];
    await tap(tester, find.text('Fix login'));
    await next.submit();
    expect(host.startThreads, [targets.first]);
  });

  for (final running in [true, false]) {
    testWidgets(
      'restart checks the remaining model before retrying ($running)',
      (tester) async {
        final store = FakePrivateText();
        final first = await restart(tester, store);
        first.state.thread.newWorktree.value = false;
        final earlier = await loseOpus(tester, first);
        await first.state.finish();
        final next = await restart(tester, store);
        host.projectList = [acmeGitProject];
        if (running) {
          host.threadList = [threadOf(earlier)];
          host.session.turnList = [turnOf(1)];
        }
        await tap(tester, find.text('Fix login'));
        await next.submit();
        if (running) {
          expect(starts(), isEmpty);
          expect(host.calls, contains('open $earlier'));
        } else {
          expect(starts().single, startOf('Fix login', 'claude-opus-5-5'));
        }
      },
    );
  }

  final again = find.text(
    'The thread for Claude Opus 5.5 was already started. '
    'Check it before you send again.',
  );

  for (final (what, change) in <(String, Future<void> Function(ChatBench))>[
    ('prompt', (chat) => chat.type('Fix the logout')),
    ('set of files', (chat) => attach(chat.tester, chat)),
    ('base branch', (chat) async => chat.state.thread.base.value = 'develop'),
    ('worktree', (chat) async => chat.state.thread.base.value = 'feature'),
    ('model option', (chat) => chat.state.thread.setModel(opusAt('high'))),
    ('tool set', (chat) => chat.state.thread.tools.pick(null)),
    (
      'project',
      (chat) async {
        chat.state.chooseStartRoot('/work/beta-web');
        await chat.tester.pumpAndSettle();
        chat.state.thread.chooseModels([choiceOf('claude-opus-5-5')]);
      },
    ),
    (
      'agent host',
      (chat) async {
        final other = FakeAgentHost()
          ..environment = 'other'
          ..providerList = host.providerList;
        other.gitBackend.current = gitStatusOf();
        await chat.state.addHost('remote', other);
        await chat.state.startOn('remote');
        chat.state.chooseStartRoot(acmeRoot);
        await chat.tester.pumpAndSettle();
        chat.state.thread.chooseModels([choiceOf('claude-opus-5-5')]);
        other.failures['start'] = 'must not start';
      },
    ),
  ]) {
    testWidgets('a retry with a changed $what offers the thread that was '
        'already started instead of starting or claiming one', (tester) async {
      final chat = await show(tester);
      final earlier = await loseOpus(tester, chat);
      host
        ..threadList = [threadOf(earlier, title: 'Earlier')]
        ..session.turnList = [turnOf(1)];
      await change(chat);
      await tester.pumpAndSettle();
      final text = chat.draft.text;
      final before = chat.state.notices.value.length;
      await chat.press(.enter);
      expectOne(again);
      expect(chat.state.notices.value, hasLength(before + 1));
      expect(starts(), hasLength(2));
      expect(chat.draft.text, text);
      expect(chat.state.thread.models.value?.single.model, 'claude-opus-5-5');

      await tap(tester, find.byKey(const Key('status open')));
      expect(chat.state.open.value.thread, earlier);
    });
  }

  testWidgets('sending once more after the earlier thread was offered starts '
      'a new one', (tester) async {
    final chat = await show(tester);
    final earlier = await loseOpus(tester, chat);
    host
      ..threadList = [threadOf(earlier)]
      ..session.turnList = [turnOf(1)];
    await chat.submit('Fix the logout');
    expect(starts(), hasLength(2));
    await chat.press(.enter);
    expect(starts().last, startOf('Fix the logout', 'claude-opus-5-5'));
    expect(host.startThreads.last, isNot(earlier));
    expect(chat.draft.text, isEmpty);
  });

  testWidgets('going back to one model opens the thread that was already '
      'started', (tester) async {
    final chat = await show(tester);
    final earlier = await loseOpus(tester, chat);
    host
      ..threadList = [threadOf(earlier)]
      ..session.turnList = [turnOf(1)];
    chat.state.thread.chooseModels(null);
    await tester.pumpAndSettle();
    await tester.sendKeyEvent(.enter);
    await tester.pumpAndSettle();
    expect(starts(), hasLength(2));
    expect(chat.state.open.value.thread, earlier);
    expectOne(
      find.text(
        'This thread was already started. Check it before you send again.',
      ),
    );
    expect(chat.draft.text, 'Fix login');
  });

  testWidgets('a thread listed before its first turn is started again under '
      'its own id', (tester) async {
    final chat = await show(tester);
    final earlier = await loseOpus(tester, chat);
    host.threadList = [threadOf(earlier)];
    await chat.press(.enter);
    expect(host.startThreads, hasLength(3));
    expect(host.startThreads.last, earlier);
    expect(chat.draft.text, isEmpty);
  });

  testWidgets('a retry the first start overtakes is no new start when its '
      'settings differ', (tester) async {
    final chat = await show(tester);
    final earlier = await loseOpus(tester, chat);
    host.threadList = [threadOf(earlier)];
    await chat.state.thread.setModel(opusAt('high'));
    final retry = host.gates['start'] = Completer<void>();
    await tester.sendKeyEvent(.enter);
    await tester.pump();
    host
      ..session.turnList = [turnOf(1)]
      ..failures['start'] = 'the thread exists';
    retry.complete();
    await tester.pumpAndSettle();
    expectOne(again);
  });

  testWidgets('uploads no thread started with are discarded', (tester) async {
    final chat = await show(tester);
    await choose(tester, [_sonnet]);
    await attach(tester, chat);
    host.openError = 'the host is busy';
    await chat.submit('Fix login');
    expect(host.discarded, isEmpty);
    final files = chat.state.composerDrafts.attachments;
    await files.remove(files.items.single.key);
    expect(host.discarded, ['att-1']);
  });

  testWidgets('what the stash gave back reaches each model once, and the one '
      'that could not start keeps all of it', (tester) async {
    final chat = await show(tester);
    final state = chat.state;
    final thread = state.thread;
    Future<void> stash() async {
      await tester.sendKeyDownEvent(.metaLeft);
      await tester.sendKeyEvent(.keyS);
      await tester.sendKeyUpEvent(.metaLeft);
      await tester.pumpAndSettle();
    }

    void expectContext(int count) {
      expect(state.composerDrafts.attachments.items, hasLength(count));
      expect(thread.diff.comments.value, hasLength(count));
      expect(thread.intent.threads.value, hasLength(count));
    }

    void expectStarted(int times) {
      expect(starts(), hasLength(times));
      expect(host.startReviewComments, hasLength(times));
      expect(host.startReferences, List.filled(times, _reference));
    }

    await choose(tester, [_sonnet]);
    await attach(tester, chat);
    thread.diff.comments.value = [_comment];
    thread.intent.threads.value = [_reference];
    await chat.type('Fix login');
    await stash();
    expectContext(0);
    await stash();
    expectContext(1);

    host.failures['start'] = 'the host is busy';
    await chat.press(.enter);
    expectStarted(2);
    expectContext(1);
    expect(chat.draft.text, 'Fix login');

    await stash();
    expectContext(0);
    await stash();
    expectContext(1);
    await chat.press(.enter);
    expectStarted(3);
    expect(starts().last, contains('Fix login claude-opus-5-5'));
    expectContext(0);
    expect(state.stash.value, isEmpty);
  });

  testWidgets('a new thread takes the threads its prompt refers to, and Tide '
      'refuses them', (tester) async {
    final chat = await show(tester);
    final state = chat.state;
    state.thread.intent.threads.value = [_reference];
    state.agents.composing.value = true;
    await chat.submit('Ask it');
    expect(starts(), isEmpty);
    expectOne(find.textContaining('Side chats do not go to another agent'));
    expect(state.thread.intent.threads.value, [_reference]);
    state.agents.composing.value = false;
    await tester.pumpAndSettle();
    await chat.submit('Use it');
    expect(host.startReferences, [_reference]);
  });

  testWidgets('nothing starts while one provider is unavailable or the '
      'project has no base branch', (tester) async {
    final chat = await show(tester);
    await choose(tester, [_codex]);
    chat.state.thread.providers.value = [
      ...host.providerList.take(1),
      providerOf(
        instance: 'codex',
        name: 'Codex',
        available: false,
        models: [modelOf('gpt-6', 'GPT-6')],
      ),
    ];
    await chat.submit('Fix login');
    expectOne(find.text('Provider for GPT-6 is unavailable.'));
    expect(starts(), isEmpty);
    expect(chat.draft.text, 'Fix login');

    final plain = await show(tester, repository: false);
    await choose(tester, [_sonnet]);
    await plain.submit('Fix login');
    expectOne(
      find.text(
        'Choose models and a base branch. Multiple models need a new thread '
        'in a Git project. Each gets its own worktree.',
      ),
    );
    expect(starts(), isEmpty);
    expect(plain.draft.text, 'Fix login');
  });

  testWidgets('Tide and new agents start one model', (tester) async {
    final chat = await show(tester);
    for (final leave in [
      () => chat.state.agents.composing.value = true,
      () {
        chat.state.agents.composing.value = false;
        chat.state.newSession(builtIn: true);
      },
    ]) {
      leave();
      await tester.pumpAndSettle();
      await tap(tester, chip('Claude Opus 5.5'));
      await shiftTap(tester, _sonnet);
      expectOne(chip('Claude Sonnet 5.5'));
      await shiftTap(tester, _opus);
      expectOne(chip('Claude Opus 5.5'));
      await tester.sendKeyEvent(.escape);
      await tester.pumpAndSettle();
    }
  });
}
