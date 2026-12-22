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

void main() {
  late FakeAgentHost host;

  Future<ChatBench> show(WidgetTester tester, {bool repository = true}) =>
      showChat(
        tester,
        open: null,
        prepare: (shown) {
          host = shown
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

  testWidgets('a changed prompt starts anew after a start nobody could '
      'confirm', (tester) async {
    final chat = await show(tester);
    await choose(tester, [_sonnet]);
    host.session.turnList = [turnOf(1)];
    host.failures['start'] = 'connection lost';
    host.failures['threads'] = 'connection lost';
    await chat.submit('Fix login');
    final unknown = host.startThreads.first;

    host.threadList = [threadOf(unknown)];
    await chat.submit('Fix the logout');
    expect(starts().last, startOf('Fix the logout', 'claude-opus-5-5'));
    expect(host.startThreads.last, isNot(unknown));
  });

  testWidgets('no model of several gives way to a fallback', (tester) async {
    final chat = await show(tester);
    final thread = chat.state.thread;
    BridgeModelFallback? standIn(BridgeModelChoice wanted) =>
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
