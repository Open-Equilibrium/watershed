import 'dart:async';
import 'dart:convert';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/files_panel.dart';
import 'package:liquid/src/agent/tabs/sliding_tabs.dart';
import 'package:liquid/src/rust/api/private_text.dart';
import 'package:liquid/src/session/private_text.dart';
import 'package:liquid/src/session/session_state.dart';

import 'chat_kit.dart';
import 'fake_backend.dart' hide agentOf;
import 'fake_private_text.dart';
import 'focus_kit.dart';
import 'subagents_panel_test.dart' show agentOf;

const _name = 'panel-tabs';

final _panel = find.byKey(const Key('right panel'));

void main() {
  setUp(readPlainMarkdown);

  late FakePrivateText store;
  setUp(() => store = FakePrivateText());

  List<String> tabs(WidgetTester tester) {
    final strip = tester.widget<SlidingTabs<String>>(
      find.descendant(of: _panel, matching: find.byType(SlidingTabs<String>)),
    );
    return [
      for (final id in strip.all)
        id == strip.selected
            ? '[${strip.look(id).title}]'
            : strip.look(id).title,
    ];
  }

  Future<ChatBench> start(
    WidgetTester tester, {
    String thread = 'thread-1',
    List<String> threads = const ['thread-1', 'thread-2'],
    void Function(FakeSession session)? prepare,
    FutureOr<LiquidPrivateText> Function()? opened,
  }) async {
    final texts = PrivateText(() async => (await opened?.call()) ?? store);
    final bench = await showChat(
      tester,
      privateText: texts,
      open: thread,
      threads: [for (final id in threads) threadOf(id, title: id)],
      prepare: (host) => prepare?.call(host.session),
    );
    unawaited(texts.load());
    await tester.pumpAndSettle();
    return bench;
  }

  String written() => [
    for (final MapEntry(:key, :value) in store.files.entries)
      if (key == _name) utf8.decode(value),
  ].join();

  testWidgets('panel tabs come back after a restart with their order, the '
      'shown one and the size', (tester) async {
    final before = await start(tester);
    await before.openPanel('Diff');
    await before.openPanel('Files');
    await tap(tester, find.byTooltip('Maximize panel'));

    await start(tester);
    expect(tabs(tester), ['Diff', '[Files]']);
    expectOne(find.byType(FilesPanel));
    expectOne(find.byTooltip('Restore panel size'));
  });

  testWidgets('a tab of Liquid’s own former Browser is dropped with its '
      'address, also in a thread that is never opened', (tester) async {
    Map<String, Object?> panel(String thread, String url) => {
      'environment': fakeEnvironment,
      'thread': thread,
      'panel': {
        'shown': true,
        'active': 0,
        'tabs': [
          {'kind': 'browser', 'url': url, 'zoom': 1, 'profile': 'default'},
          if (thread == 'thread-1') {'kind': 'diff'},
        ],
      },
    };
    store.files[_name] = utf8.encode(
      jsonEncode({
        'panels': [
          panel('thread-1', 'https://one.example/'),
          panel('thread-2', 'https://two.example/'),
        ],
      }),
    );
    await start(tester);
    expect(tabs(tester), ['[Diff]']);
    expect(
      written(),
      allOf(
        contains('thread-1'),
        isNot(contains('.example')),
        isNot(contains('thread-2')),
      ),
    );
  });

  testWidgets('each thread gets back its own tabs, and a hidden panel stays '
      'hidden', (tester) async {
    final before = await start(tester);
    await before.openPanel('Diff');
    await before.open('thread-2');
    await before.openPanel('Files');
    await before.togglePanel();

    final chat = await start(tester);
    expect(tabs(tester), ['[Diff]']);
    await chat.open('thread-2');
    expectNone(_panel);
    await chat.togglePanel();
    expect(tabs(tester), ['[Files]']);
  });

  testWidgets('removing an agent host takes the entries of its threads with '
      'it, opened or not, and nothing brings them back', (tester) async {
    Future<void> join(ChatBench chat) async {
      await chat.state.addHost(
        'build-box',
        FakeAgentHost()
          ..environment = 'env-box'
          ..threadList = [
            for (final id in ['far', 'unopened']) threadOf(id, title: id),
          ],
      );
      await tester.pumpAndSettle();
    }

    Future<void> open(ChatBench chat, String thread) async {
      await chat.state.openThread(thread, address: 'build-box', root: acmeRoot);
      await tester.pumpAndSettle();
    }

    final before = await start(tester);
    await join(before);
    await before.openPanel('Diff');
    for (final id in ['far', 'unopened']) {
      await open(before, id);
      await before.openPanel('Files');
    }
    expect(written(), allOf(contains('"far"'), contains('"unopened"')));

    final chat = await start(tester);
    await join(chat);
    await open(chat, 'far');
    expect(tabs(tester), ['[Files]']);
    await chat.state.removeHost('build-box');
    await tester.pumpAndSettle();
    await chat.open('thread-1');
    await chat.openPanel('Files');
    expect(written(), allOf(contains('thread-1'), isNot(contains('env-box'))));

    await join(chat);
    await open(chat, 'far');
    expectNone(_panel);
    await chat.openPanel('Diff');
    expect(tabs(tester), ['[Diff]']);
    expect(written(), contains('env-box'));

    final offline = await start(tester);
    expect(written(), contains('env-box'));
    await offline.state.removeHost('build-box');
    await tester.pumpAndSettle();
    expect(written(), allOf(contains('thread-1'), isNot(contains('env-box'))));
  });

  testWidgets('a restored tab of a lost shell goes without closing it', (
    tester,
  ) async {
    final before = await start(tester);
    await before.openPanel('Terminal');
    await before.openPanel('Diff');
    final chat = await start(
      tester,
      prepare: (session) => session.terminalList = ['term-2'],
    );
    expect(tabs(tester), ['[Diff]']);
    expect(chat.session.calls, isNot(contains('terminal close term-1')));
  });

  testWidgets('a thread deleted elsewhere takes its entry with it', (
    tester,
  ) async {
    final before = await start(tester, thread: 'thread-2');
    await before.openPanel('Diff');
    await start(tester, threads: ['thread-1']);
    expect(store.files, isEmpty);
  });

  testWidgets('a server listing before restore keeps the saved selection', (
    tester,
  ) async {
    final before = await start(tester);
    await before.openPanel('Diff');
    final gate = Completer<LiquidPrivateText>();
    await start(
      tester,
      opened: () => gate.future,
      prepare: (session) =>
          session.browserTabList = [browserTabOf('b', title: 'Preview')],
    );
    gate.complete(store);
    await tester.pumpAndSettle();
    expect(tabs(tester), ['[Diff]', 'Preview']);
  });

  testWidgets('saved tabs join a tab opened while the store loads', (
    tester,
  ) async {
    final before = await start(tester);
    await before.openPanel('Diff');
    await before.openPanel('Files');
    await before.openPanel('Diff');
    final gate = Completer<LiquidPrivateText>();
    final chat = await start(tester, opened: () => gate.future);
    await chat.openPanel('Files');
    gate.complete(store);
    await tester.pumpAndSettle();
    expect(tabs(tester), ['Diff', '[Files]']);
    await start(tester);
    expect(tabs(tester), ['Diff', '[Files]']);
  });

  testWidgets('a tab opened before the store opened is written', (
    tester,
  ) async {
    final gate = Completer<LiquidPrivateText>();
    final chat = await start(tester, opened: () => gate.future);
    await chat.openPanel('Files');
    gate.complete(store);
    await tester.pumpAndSettle();
    expect(written(), contains('thread-1'));
  });

  testWidgets('a kept tab this version does not know is left out', (
    tester,
  ) async {
    store.files[_name] = utf8.encode(
      jsonEncode({
        'panels': [
          {
            'environment': fakeEnvironment,
            'thread': 'thread-1',
            'panel': {
              'shown': true,
              'active': 0,
              'tabs': [
                {'kind': 'hologram'},
                {'kind': 'diff'},
              ],
            },
          },
        ],
      }),
    );
    await start(tester);
    expect(tabs(tester), ['[Diff]']);
  });

  testWidgets('a tab on a linked subagent is written with its environment', (
    tester,
  ) async {
    final chat = await start(
      tester,
      prepare: (session) => session.family = lineageOf(
        subagents: [agentOf('Far', elsewhere: ('studio', 'env-studio', 'far'))],
      ),
    );
    await chat.openPanel('Subagents');
    await tap(tester, find.text('Far'));
    expect(written(), contains('env-studio'));
  });
}
