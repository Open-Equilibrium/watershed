import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/permissions_menu.dart';
import 'package:liquid/src/rust/api/session.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/workspace/media_block.dart' show MediaSource;

import 'chat_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';
import 'issues_page_test.dart' show detailOf, issueOf;
import 'sets_kit.dart' show hostSetsOf;

const _opus = Key('model claudeAgent claude-opus-5-5');
const _sonnet = Key('model claudeAgent claude-sonnet-5-5');
const _codex = Key('model codex gpt-6');
const _ownWorktrees = 'Each model starts in its own worktree.';
const _gpt = BridgeModelChoice(
  instance: 'codex',
  model: 'gpt-6',
  optionIds: [],
  values: [],
);
const _annotation = BridgePreviewAnnotation(
  pageUrl: 'http://localhost:3000/',
  comment: 'Larger',
  elements: [],
  regionCount: 0,
  strokeCount: 0,
  screenshot: 'shot.png',
  styleChanges: [],
);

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

  Future<ChatBench> show(WidgetTester tester, {bool repository = true}) =>
      showChat(
        tester,
        open: null,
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
    await tester.sendKeyDownEvent(LogicalKeyboardKey.shiftLeft);
    await tap(tester, find.byKey(row));
    await tester.sendKeyUpEvent(LogicalKeyboardKey.shiftLeft);
    await tester.pumpAndSettle();
  }

  Future<void> choose(WidgetTester tester, List<Key> rows) async {
    await tap(tester, chip('Claude Opus 5.5'));
    for (final row in rows) {
      if (row == _codex) await tap(tester, find.byTooltip('Codex'));
      await shiftTap(tester, row);
    }
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
  }

  Future<void> attach(WidgetTester tester, ChatBench chat) async {
    await chat.state.composerDrafts.attachments.add(
      Future.value([MediaSource.bytes('log.txt', Uint8List(3))]),
      chat.state.composerEnvironment,
    );
    await tester.pumpAndSettle();
  }

  Iterable<String> starts() =>
      host.calls.where((call) => call.startsWith('start '));

  String startOf(String text, String model, {String base = 'main'}) =>
      'start $text $model base=$base worktree=null fullAccess';

  testWidgets('Shift picks several models for a new thread, by mouse or by '
      'Enter, and a plain pick returns to one', (tester) async {
    await show(tester);
    await tap(tester, chip('Claude Opus 5.5'));
    await shiftTap(tester, _sonnet);
    expectOne(chip('Claude Opus 5.5, Claude Sonnet 5.5'));
    await tap(tester, find.byTooltip('Codex'));
    await chord(tester, LogicalKeyboardKey.shiftLeft, LogicalKeyboardKey.enter);
    expectOne(chip('Claude Opus 5.5, Claude Sonnet 5.5, 1 more'));
    expectOne(find.byTooltip('Claude Opus 5.5, Claude Sonnet 5.5, GPT-6'));
    await tap(tester, find.byTooltip('Claude'));
    await shiftTap(tester, _opus);
    expectOne(chip('Claude Sonnet 5.5, GPT-6'));
    await tap(tester, find.byKey(_opus));
    expectOne(chip('Claude Opus 5.5'));
    await shiftTap(tester, _opus);
    expectOne(chip('Claude Opus 5.5'));
  });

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

  testWidgets('several models each start in their own worktree, which the '
      'workspace says and never offers to change', (tester) async {
    final chat = await show(tester);
    chat.state.thread.newWorktree.value = false;
    await choose(tester, [_sonnet]);
    expectOne(find.byTooltip(_ownWorktrees));
    await tap(tester, chip('New worktree'));
    expectNone(find.text('Current checkout'));
    await tap(tester, find.text('From main'));
    await tap(tester, find.text('develop'));
    await chat.submit('Fix login');
    expect(starts(), [
      startOf('Fix login', 'claude-opus-5-5', base: 'develop'),
      startOf('Fix login', 'claude-sonnet-5-5', base: 'develop'),
    ]);
  });

  testWidgets('one prompt with its files starts a thread per model with the '
      'permissions shown, and the models stay chosen', (tester) async {
    final chat = await show(tester);
    await chat.state.thread.setPermissions(BridgePermissions.supervised);
    await choose(tester, [_sonnet, _codex]);
    await attach(tester, chat);
    await chat.submit('Fix login');
    expect(starts(), hasLength(3));
    expect(starts().every((call) => call.contains('supervised')), isTrue);
    expect(starts().every((call) => call.contains('att-1')), isTrue);
    expect(host.startThreads.toSet(), hasLength(3));
    expect(chat.draft.text, isEmpty);
    expect(chat.state.composerDrafts.attachments.items, isEmpty);
    expectOne(find.text('Started 3 threads in background'));
    expect(chat.state.thread.draft, isTrue);
    expectOne(chip('Claude Opus 5.5, Claude Sonnet 5.5, 1 more'));
  });

  testWidgets('a model that could not start stays chosen with the prompt and '
      'its files, and only it starts again', (tester) async {
    final chat = await show(tester);
    await choose(tester, [_sonnet]);
    await attach(tester, chat);
    host.failures['start'] = 'the host is busy';
    await chat.submit('Fix login');
    expectOne(find.text('Could not start Claude Opus 5.5: the host is busy'));
    expect(
      chat.state.notices.value.map((notice) => notice.text),
      contains('Started 1 thread in background'),
    );
    expect(chat.draft.text, 'Fix login');
    expect(chat.state.composerDrafts.attachments.items, hasLength(1));
    expectOne(chip('Claude Opus 5.5'));
    expectOne(find.byTooltip(_ownWorktrees));

    host.calls.clear();
    await chat.press(LogicalKeyboardKey.enter);
    expect(starts(), hasLength(1));
    expect(starts().single, contains('claude-opus-5-5 base=main'));
    expect(chat.draft.text, isEmpty);
  });

  testWidgets('a start whose answer got lost is looked up and never sent '
      'twice', (tester) async {
    final chat = await show(tester);
    await choose(tester, [_sonnet]);
    host.session.turnList = [turnOf(1)];
    final lost = host.gates['start'] = Completer<void>();
    await chat.type('Fix login');
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pump();
    host.threadList = [threadOf(host.startThreads.first)];
    host.failures['start'] = 'connection lost';
    lost.complete();
    await tester.pumpAndSettle();
    expectOne(find.text('Started 2 threads in background'));
    expect(starts(), hasLength(2));
    expect(chat.draft.text, isEmpty);
  });

  testWidgets('a start nobody can confirm keeps its prompt, and the retry '
      'asks for that thread first', (tester) async {
    final chat = await show(tester);
    await choose(tester, [_sonnet]);
    host.session.turnList = [turnOf(1)];
    host.failures['start'] = 'connection lost';
    host.failures['threads'] = 'connection lost';
    await chat.submit('Fix login');
    expect(chat.draft.text, 'Fix login');
    final unknown = host.startThreads.first;

    host.threadList = [threadOf(unknown)];
    await chat.press(LogicalKeyboardKey.enter);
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

  final again = find.text(
    'The thread for Claude Opus 5.5 was already started. '
    'Check it before you send again.',
  );

  for (final (what, change) in <(String, Future<void> Function(ChatBench))>[
    ('prompt', (chat) => chat.type('Fix the logout')),
    ('set of files', (chat) => attach(chat.tester, chat)),
    ('base branch', (chat) async => chat.state.thread.base.value = 'develop'),
    (
      'permission mode',
      (chat) => chat.state.thread.setPermissions(BridgePermissions.supervised),
    ),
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
      await chat.press(LogicalKeyboardKey.enter);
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
    await chat.press(LogicalKeyboardKey.enter);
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
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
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
    await chat.press(LogicalKeyboardKey.enter);
    expect(host.startThreads, hasLength(3));
    expect(host.startThreads.last, earlier);
    expect(chat.draft.text, isEmpty);
  });

  testWidgets('a retry that the running first start overtakes is no new start '
      'when its settings differ', (tester) async {
    final chat = await show(tester);
    final earlier = await loseOpus(tester, chat);
    host.threadList = [threadOf(earlier)];
    await chat.state.thread.setPermissions(BridgePermissions.supervised);
    final retry = host.gates['start'] = Completer<void>();
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pump();
    host
      ..session.turnList = [turnOf(1)]
      ..failures['start'] = 'the thread exists';
    retry.complete();
    await tester.pumpAndSettle();
    expectOne(again);
    expect(chat.draft.text, 'Fix login');
  });

  for (final (what, change, left) in [
    (
      'changed options',
      (ThreadSession thread) => thread.setModel(opusAt('high')),
      [opusAt('high')],
    ),
    (
      'another model added',
      (ThreadSession thread) async =>
          thread.chooseModels([...thread.models.value!, _gpt]),
      [choiceOf('claude-opus-5-5'), _gpt],
    ),
    (
      'only the started model chosen',
      (ThreadSession thread) async {
        thread.chooseModels(null);
        await thread.setModel(choiceOf('claude-sonnet-5-5'));
      },
      [choiceOf('claude-opus-5-5')],
    ),
  ]) {
    testWidgets('a started model leaves the choice even with $what while the '
        'starts run', (tester) async {
      final chat = await show(tester);
      await choose(tester, [_sonnet]);
      final opus = host.gates['start'] = Completer<void>();
      await chat.type('Fix login');
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      await tester.pump();
      final thread = chat.state.thread;
      expect(thread.starting.value, isTrue);
      await change(thread);
      host.failures['start'] = 'the host is busy';
      opus.complete();
      await tester.pumpAndSettle();
      List<Object?> shown(BridgeModelChoice choice) => [
        choice.instance,
        choice.model,
        ...choice.values,
      ];
      expect(thread.models.value!.map(shown), left.map(shown));
      expect(chat.draft.text, 'Fix login');
    });
  }

  testWidgets('uploads stay with the thread that started, also when their '
      'chip is removed later', (tester) async {
    final chat = await show(tester);
    await choose(tester, [_sonnet]);
    await attach(tester, chat);
    void annotate() => chat.state.thread.annotate(
      _annotation,
      send: false,
      screenshot: Uint8List(3),
    );
    annotate();
    host.failures['start'] = 'the host is busy';
    await chat.submit('Fix login');
    expect(starts().every((call) => call.contains('att-1,att-2')), isTrue);
    expect(host.discarded, isEmpty);
    final files = chat.state.composerDrafts.attachments;
    await files.remove(files.items.single.key);
    await tester.pumpAndSettle();
    expect(host.discarded, isEmpty);
  });

  testWidgets('uploads no thread started with are discarded', (tester) async {
    final chat = await show(tester);
    await choose(tester, [_sonnet]);
    await attach(tester, chat);
    chat.state.thread.annotate(
      _annotation,
      send: false,
      screenshot: Uint8List(3),
    );
    host.openError = 'the host is busy';
    await chat.submit('Fix login');
    expect(host.discarded, ['att-2']);
    final files = chat.state.composerDrafts.attachments;
    await files.remove(files.items.single.key);
    expect(host.discarded, ['att-2', 'att-1']);
  });

  testWidgets('what the stash gave back reaches each model once, and the one '
      'that could not start keeps all of it', (tester) async {
    final chat = await show(tester);
    final state = chat.state;
    final thread = state.thread;
    Future<void> stash() async {
      await tester.sendKeyDownEvent(LogicalKeyboardKey.metaLeft);
      await tester.sendKeyEvent(LogicalKeyboardKey.keyS);
      await tester.sendKeyUpEvent(LogicalKeyboardKey.metaLeft);
      await tester.pumpAndSettle();
    }

    void expectContext(int count) {
      expect(state.composerDrafts.attachments.items, hasLength(count));
      expect(thread.diff.comments.value, hasLength(count));
      expect(state.annotations.value, hasLength(count));
      expect(thread.intent.threads.value, hasLength(count));
    }

    void expectStarted(int times) {
      expect(starts(), hasLength(times));
      expect(host.startReviewComments, hasLength(times));
      expect(host.startPreviewAnnotations, hasLength(times));
      expect(host.startReferences, List.filled(times, _reference));
    }

    await choose(tester, [_sonnet]);
    await attach(tester, chat);
    thread.diff.comments.value = [_comment];
    thread.intent.threads.value = [_reference];
    thread.annotate(_annotation, send: false, screenshot: Uint8List(3));
    await chat.type('Fix login');
    await stash();
    expectContext(0);
    await stash();
    expectContext(1);

    host.failures['start'] = 'the host is busy';
    await chat.press(LogicalKeyboardKey.enter);
    expectStarted(2);
    expectContext(1);
    expect(chat.draft.text, 'Fix login');

    await stash();
    expectContext(0);
    await stash();
    expectContext(1);
    await chat.press(LogicalKeyboardKey.enter);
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

  testWidgets('no model of several gives way to a fallback', (tester) async {
    final chat = await show(tester);
    final thread = chat.state.thread;
    BridgeModelFallback? standIn(BridgeModelChoice wanted, String? _) =>
        wanted.model == 'claude-opus-5-5'
        ? BridgeModelFallback(choice: _gpt, provider: 'Claude')
        : null;
    await choose(tester, [_sonnet]);
    host.fallbackFor = standIn;
    await chat.state.loadStart();
    await tester.pumpAndSettle();
    expect(thread.model.value!.model, 'claude-opus-5-5');
    expectNone(find.text('Using GPT-6'));

    final fresh = await show(tester);
    host.fallbackFor = standIn;
    await fresh.state.loadStart();
    await tester.pumpAndSettle();
    expectOne(find.text('Using GPT-6'));
    await tap(tester, chip('GPT-6'));
    await tap(tester, find.byTooltip('Claude'));
    await shiftTap(tester, _sonnet);
    expectOne(chip('GPT-6, Claude Sonnet 5.5'));
    expectNone(find.text('Using GPT-6'));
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

  testWidgets('every thread started from an issue gets its text and link, and '
      'a branch of its own', (tester) async {
    final chat = await show(tester);
    final issue = issueOf(number: 97, title: 'CSV export breaks on commas');
    host.gitBackend.issueDetails[issue.reference.key] = detailOf(
      summary: issue,
    );
    await chat.state.thread.pickIssue(issue);
    await choose(tester, [_sonnet]);
    await chat.submit('Fix it');
    expect(starts(), hasLength(2));
    expect(starts().every((call) => call.contains('Issue #97')), isTrue);
    expect(starts().any((call) => call.contains('branch=')), isFalse);
    for (final thread in host.startThreads) {
      expect(
        host.calls.where((call) => call.startsWith('link $thread ')),
        hasLength(1),
      );
    }
    expect(chat.state.thread.issue.value, isNull);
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
      await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      await tester.pumpAndSettle();
    }
  });
}
