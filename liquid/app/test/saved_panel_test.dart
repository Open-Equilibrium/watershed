import 'dart:async';
import 'dart:convert';

import 'package:flterm/flterm.dart' show TerminalView;
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/chat_settings.dart';
import 'package:liquid/src/agent/files_panel.dart';
import 'package:liquid/src/agent/right_panels.dart' show popupLimit;
import 'package:liquid/src/agent/tabs/sliding_tabs.dart';
import 'package:liquid/src/browser/browser_defaults.dart';
import 'package:liquid/src/browser/browser_engine.dart';
import 'package:liquid/src/browser/browser_profiles.dart';
import 'package:liquid/src/rust/api/details.dart';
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
    ChatSettingsController? chat,
  }) async {
    final texts = PrivateText(() async => (await opened?.call()) ?? store);
    final bench = await showChat(
      tester,
      chat: chat,
      privateText: texts,
      open: thread,
      threads: [for (final id in threads) threadOf(id, title: id)],
      prepare: (host) => prepare?.call(host.session),
    );
    unawaited(texts.load());
    await tester.pumpAndSettle();
    return bench;
  }

  Future<ChatBench> far(WidgetTester tester) async {
    final chat = await start(tester);
    await chat.state.addHost(
      'build-box',
      FakeAgentHost()
        ..environment = 'env-box'
        ..threadList = [threadOf('far', title: 'far')],
    );
    await chat.state.openThread('far', address: 'build-box', root: acmeRoot);
    await tester.pumpAndSettle();
    return chat;
  }

  String written() => [
    for (final MapEntry(:key, :value) in store.files.entries)
      if (key == _name) utf8.decode(value),
  ].join();

  testWidgets('panel tabs come back after a restart with their order, the '
      'shown one and the size, and a hidden page loads once it is shown', (
    tester,
  ) async {
    final before = await start(tester);
    await before.openPanel('Browser');
    await before.browseTo('example.com/a');
    before.engines.single.finished(
      BrowserStatus(
        url: Uri.parse('https://example.com/a'),
        title: 'Private inbox',
      ),
    );
    await tester.pumpAndSettle();
    expect(tabs(tester), ['[Private inbox]']);
    expect(
      written(),
      allOf(contains('example.com/a'), isNot(contains('Private inbox'))),
    );
    await before.openPanel('Diff');
    await before.openPanel('Files');
    await tap(tester, find.byTooltip('Maximize panel'));

    final chat = await start(tester);
    expect(tabs(tester), ['example.com', 'Diff', '[Files]']);
    expectOne(find.byType(FilesPanel));
    expectOne(find.byTooltip('Restore panel size'));
    expect(chat.engines, isEmpty);
    await tap(tester, chat.tab('example.com'));
    expect(chat.addressText, contains('example.com/a'));
    expect(chat.engines.single.loads, [Uri.parse('https://example.com/a')]);
  });

  testWidgets('a tab comes back in its profile, an Incognito tab is never '
      'written, and a tab of a removed profile stays away', (tester) async {
    const work = 'aaaaaaaa-0000-4000-8000-000000000001';
    const home = 'aaaaaaaa-0000-4000-8000-000000000002';
    ChatSettingsController settings(List<BrowserProfile> own) =>
        ChatSettingsController(
          ChatSettings(
            browser: BrowserDefaults(profiles: BrowserProfiles(own: own)),
          ),
        );
    const kept = BrowserProfile(work, 'Work');
    final before = await start(
      tester,
      chat: settings(const [kept, BrowserProfile(home, 'Home')]),
    );
    for (final (name, url) in [
      ('Work', 'work.dev'),
      ('Home', 'home.dev'),
      ('Incognito', 'secret.dev'),
    ]) {
      await before.openBrowserIn(name);
      await before.browseTo(url);
    }
    expect(
      [for (final engine in before.engines) engine.profile],
      [work, home, 'incognito'],
    );
    expect(tabs(tester), ['work.dev', 'home.dev', '[secret.dev]']);
    expect(written(), allOf(contains('work.dev'), isNot(contains('secret'))));

    final chat = await start(tester, chat: settings(const [kept]));
    expect(tabs(tester), ['[work.dev]']);
    expect(chat.engines.single.profile, work);
  });

  testWidgets('tabs a page opened come back as the person’s own: they load '
      'when shown and leave a page its full number of new ones', (
    tester,
  ) async {
    final before = await start(tester);
    await before.openPanel('Browser');
    await before.browseTo('a.dev');
    final opener = before.engines.single;
    for (var number = 1; number <= popupLimit; number++) {
      opener.popup('https://b$number.dev/');
    }
    await tester.pumpAndSettle();

    final chat = await start(tester);
    expect(tabs(tester), [
      'a.dev',
      for (var number = 1; number < popupLimit; number++) 'b$number.dev',
      '[b$popupLimit.dev]',
    ]);
    final page = chat.engines.single;
    expect(page.loads, [Uri.parse('https://b$popupLimit.dev/')]);
    page.popup('https://c.dev/');
    await tester.pumpAndSettle();
    expect(tabs(tester).last, '[c.dev]');
    expect(chat.engines.last.loads, [Uri.parse('https://c.dev/')]);
  });

  testWidgets('a tab on an agent host’s port comes back with its address and '
      'connects only on Open', (tester) async {
    List<String> relays(ChatBench chat) => [
      for (final call in (chat.state.thread.session! as FakeSession).calls)
        if (call.startsWith('preview open')) call,
    ];

    final before = await far(tester);
    await before.openPanel('Browser');
    await before.browseTo('localhost:3000');
    expect(relays(before), ['preview open 3000']);

    final chat = await far(tester);
    expect(chat.addressText, contains('localhost:3000'));
    expect(relays(chat), isEmpty);
    expect(chat.engines.single.loads, isEmpty);
    await tap(tester, find.text('Open'));
    expect(relays(chat), ['preview open 3000']);
    expect(chat.engines.single.loads, hasLength(1));
  });

  testWidgets('a tab that a page of an agent host opened stays limited after '
      'a restart', (tester) async {
    final before = await far(tester);
    await before.openPanel('Browser');
    await before.browseTo('a.dev');
    before.engines.single.popup('https://b.dev/');
    await tester.pumpAndSettle();
    before.engines.last
      ..reach = (port: null)
      ..navigated(BrowserStatus(url: Uri.parse('https://b.dev/')));
    await tester.pumpAndSettle();

    final chat = await far(tester);
    expect(chat.engines.single.loads, [Uri.parse('https://b.dev/')]);
    expect(chat.engines.single.reach, (port: null));
    await tap(tester, chat.tab('a.dev'));
    expect(chat.engines.last.reach, isNull);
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

  testWidgets('a restored terminal takes up the running shell and never '
      'starts one, and a tab whose shell is gone goes', (tester) async {
    final before = await start(tester);
    await before.openPanel('Terminal');
    await before.openPanel('Terminal');
    await before.openPanel('Diff');

    final chat = await start(
      tester,
      prepare: (session) => session.terminalList = ['term-2'],
    );
    expect(tabs(tester), ['Terminal 2', '[Diff]']);
    bool terminal(String call) => call.startsWith('terminal ');
    expect(chat.session.calls.where(terminal), isEmpty);

    await tap(tester, chat.tab('Terminal 2'));
    expectOne(find.byType(TerminalView));
    expect(
      chat.session.calls.where(terminal),
      isNot(anyElement(startsWith('terminal open'))),
    );
    expect(chat.session.terminalOutput['term-2']!.hasListener, isTrue);
    expect(chat.session.calls, isNot(contains('terminal close term-1')));

    await chat.openPanel('Terminal');
    expect(tabs(tester), ['Terminal 2', 'Diff', '[Terminal 1]']);
    expect(chat.session.calls, contains(startsWith('terminal open term-1')));
  });

  testWidgets('the last closed tab and a deleted thread take their entry '
      'with them, also when it was deleted elsewhere', (tester) async {
    final chat = await start(tester);
    await chat.openPanel('Diff');
    await chat.open('thread-2');
    await chat.openPanel('Diff');
    expect(written(), allOf(contains('thread-1'), contains('thread-2')));

    final again = await start(tester, thread: 'thread-2');
    await again.state.deleteThreads([
      again.state.recent.value.firstWhere(
        (listed) => listed.thread.id == 'thread-1',
      ),
    ]);
    await tester.pumpAndSettle();
    expect(written(), isNot(contains('thread-1')));
    await tap(tester, find.bySemanticsLabel('Close Diff'));
    expect(store.files, isEmpty);

    await again.openPanel('Diff');
    expect(written(), contains('thread-2'));
    await start(tester, threads: ['thread-1']);
    expect(store.files, isEmpty);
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

  testWidgets('without the keychain the tabs last until Liquid quits and '
      'nothing is written; once it opens, open tabs win over kept ones', (
    tester,
  ) async {
    final before = await start(tester);
    await before.openPanel('Diff');
    final kept = written();

    final gate = Completer<LiquidPrivateText>();
    final chat = await start(tester, opened: () => gate.future);
    await chat.openPanel('Files');
    expect(tabs(tester), ['[Files]']);
    expect(written(), kept);
    gate.complete(store);
    await tester.pumpAndSettle();
    expect(tabs(tester), ['[Files]']);
    expect(written(), isNot(kept));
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
                {'kind': 'terminal', 'terminals': <String>[]},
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

  testWidgets('a tab on a subagent Liquid cannot reach itself comes back '
      'without anything of it kept', (tester) async {
    BridgeSubagent far() =>
        agentOf('Far', elsewhere: ('studio', 'env-studio', 'far'));
    void prepare(FakeSession session) =>
        session.family = lineageOf(subagents: [far()]);
    final before = await start(tester, prepare: prepare);
    await before.openPanel('Subagents');
    await tap(tester, find.text('Far'));
    expect(
      written(),
      allOf(contains('env-studio'), contains('"far"'), isNot(contains('Far'))),
    );
    final chat = await start(tester, prepare: prepare);
    expect(tabs(tester).last, '[Far]');
    expect(chat.session.calls, contains('linked env-studio far'));
  });
}
