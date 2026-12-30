import 'dart:convert';

import 'package:flutter/gestures.dart' show kSecondaryButton;
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/chat_settings.dart';
import 'package:liquid/src/agent/server_browser_tab.dart';
import 'package:liquid/src/agent/session_menus.dart' show openerOf;
import 'package:liquid/src/agent/session_menus.dart';
import 'package:liquid/src/agent/tabs/sliding_tabs.dart';
import 'package:liquid/src/browser/browser_defaults.dart';
import 'package:liquid/src/rust/api/browser.dart';
import 'package:liquid/src/rust/api/markdown.dart';
import 'package:liquid/src/rust/api/section.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/workspace/markdown_view.dart';
import 'package:liquid/src/workspace/section/section_links.dart';

import 'card_harness.dart' show recordOpens;
import 'card_servers_test.dart' show serverOf;
import 'chat_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';

const _page = 'https://example.com';
const _local = 'http://localhost:3000/';
final _miniPlayer = find.byKey(const Key('browser mini player'));
final _serverStatus = find.byKey(const Key('server browser status'));

BridgePasted linkTo(String url, String text) => BridgePasted(
  kind: .paragraph,
  paragraph: BridgeParagraph(
    id: '',
    style: .paragraph,
    indent: 0,
    runs: [
      BridgeRun(
        text: text,
        marks: [BridgeMark(kind: .link, url: url)],
      ),
    ],
  ),
  language: '',
  text: '',
);

BridgeBrowserViewItem _viewMessage(Map<String, Object?> json) =>
    BridgeBrowserViewItem(
      kind: .message,
      frame: Uint8List(0),
      message: jsonEncode(json),
      code: 0,
    );

const _youControl = {
  'type': 'control',
  'canOperate': true,
  'controller': 'you',
  'dialog': null,
};

List<String> _recordBrowse() {
  final browsed = <String>[];
  final browse = Links.browse;
  Links.browse = (url) async => browsed.add(url);
  addTearDown(() => Links.browse = browse);
  return browsed;
}

String _serverTabInFront(WidgetTester tester) =>
    tester.widget<ServerBrowserTab>(find.byType(ServerBrowserTab)).tab.tab;

void main() {
  setUp(readPlainMarkdown);

  Future<void> listServerTabs(
    ChatBench chat,
    List<BridgeServerBrowserTab> tabs,
  ) async {
    chat.session.browserTabUpdates.add(tabs);
    await chat.tester.pumpAndSettle();
  }

  testWidgets('T3’s server browser tabs sit after the other tabs, titled like '
      'T3’s, and close there', (tester) async {
    final chat = await showChat(tester);
    await chat.openPanel('Diff');
    await listServerTabs(chat, [
      browserTabOf('t1', title: 'Dashboard', url: 'http://localhost:3000/'),
      browserTabOf('t2', url: 'http://localhost:5173/'),
      browserTabOf('t3', agent: true, hidden: true),
    ]);
    expectOne(find.text('Dashboard'));
    expectOne(chat.tab('localhost:5173'));
    expect(
      tester.widget<SlidingTabs<String>>(find.byType(SlidingTabs<String>)).all,
      hasLength(3),
    );
    await tap(tester, find.text('Dashboard'));
    expectOne(_serverStatus);
    await tap(tester, find.bySemanticsLabel('Close Dashboard'));
    expect(chat.actions, contains('browser close t1'));
    expectNone(find.text('Dashboard'));
    expectOne(_serverStatus);
    await tap(tester, chat.tab('Diff'));
    expectNone(_serverStatus);
  });

  testWidgets('an agent’s reveal floats its server tab over the chat unless '
      'Auto-show floating preview is off and the agent does not insist', (
    tester,
  ) async {
    final settings = ChatSettingsController();
    final chat = await showChat(tester, chat: settings);
    BridgeServerBrowserTab tab(
      String id, {
      String? reveal,
      bool force = false,
    }) => browserTabOf(
      id,
      agent: true,
      hidden: reveal == null,
      reveal: reveal,
      revealForce: force,
    );
    await listServerTabs(chat, [tab('t1')]);
    await listServerTabs(chat, [tab('t1', reveal: 'r1')]);
    expectOne(_miniPlayer);
    expectOne(find.text('Connecting...'));
    await tap(tester, find.byTooltip('Close floating preview'));
    expectNone(find.byType(ServerBrowserTab));

    settings.change(settings.value.copyWith(autoShowFloatingPreview: false));
    await listServerTabs(chat, [tab('t1', reveal: 'r1'), tab('t2')]);
    await listServerTabs(chat, [
      tab('t1', reveal: 'r1'),
      tab('t2', reveal: 'r2'),
    ]);
    expectNone(_miniPlayer);
    await listServerTabs(chat, [
      tab('t1', reveal: 'r3', force: true),
      tab('t2', reveal: 'r2'),
    ]);
    expectOne(_serverStatus);
  });

  testWidgets('a popup the person opened comes to the front, and closing it '
      'returns to its opener', (tester) async {
    final chat = await showChat(tester);
    final opener = browserTabOf('t1', url: 'https://a.dev/', title: 'Shop');
    final other = browserTabOf('t0', url: 'https://b.dev/', title: 'Other');
    final popup = browserTabOf(
      't2',
      url: 'https://pay.dev/',
      title: 'Pay',
      opener: 't1',
    );
    await chat.openPanel('Diff');
    await listServerTabs(chat, [other, opener]);
    await tap(tester, find.text('Shop'));
    final view = chat.session.browserViews.values.last;
    view.add(_viewMessage(_youControl));
    await tester.pumpAndSettle();
    await tap(tester, find.byKey(const Key('server browser frame')));
    await key(tester, .keyQ);
    view.add(_viewMessage({'type': 'popup', 'tabId': 't2'}));
    await tester.pumpAndSettle();
    await listServerTabs(chat, [other, opener, popup]);
    expect(_serverTabInFront(tester), 't2');
    await listServerTabs(chat, [other, opener]);
    expect(_serverTabInFront(tester), 't1');
  });

  testWidgets('a server page’s sign-in opens in this computer’s browser only '
      'where this computer reaches the page', (tester) async {
    final chat = await showChat(tester);
    bool opens(String url) => openerOf(chat.state, Uri.parse(url)) != null;
    expect(opens('https://a.dev/'), isTrue);
    expect(opens('http://localhost:3000/'), isTrue);
    expect(opens('http://a.dev/'), isTrue);
    for (final other in ['file:///etc/hosts', 'ssh://a.dev/', 'http:a.dev']) {
      expect(opens(other), isFalse, reason: other);
    }
    await chat.state.addHost('studio', FakeAgentHost()..environment = 'studio');
    await chat.state.openThread('thread-1', address: 'studio', root: acmeRoot);
    await tester.pumpAndSettle();
    expect(opens('https://a.dev/'), isTrue);
    expect(opens('http://localhost:3000/'), isFalse);
    expect(opens('https://127.0.0.1:3000/'), isFalse);
  });

  testWidgets('a floating popup that closes does not float its opener while '
      'the panel shows it', (tester) async {
    final chat = await showChat(tester);
    final opener = browserTabOf('t1', url: 'https://a.dev/', title: 'Shop');
    final popup = browserTabOf('t2', url: 'https://pay.dev/', opener: 't1');
    await chat.openPanel('Diff');
    await listServerTabs(chat, [opener]);
    await tap(tester, find.text('Shop'));
    await tap(tester, find.byTooltip('Float preview over chat'));
    expectOne(_miniPlayer);
    final view = chat.session.browserViews.values.last;
    view.add(_viewMessage(_youControl));
    await tester.pumpAndSettle();
    await tap(tester, find.byKey(const Key('server browser frame')));
    await key(tester, .keyQ);
    view.add(_viewMessage({'type': 'popup', 'tabId': 't2'}));
    await listServerTabs(chat, [opener, popup]);
    await chat.togglePanel();
    expect(_serverTabInFront(tester), 't1');
    expectOne(_miniPlayer);
    await listServerTabs(chat, [opener]);
    expectNone(_miniPlayer);
  });

  testWidgets('Browser opens a tab of the agent host’s browser at the chosen '
      'size, and closing the panel floats a page but no empty tab', (
    tester,
  ) async {
    final settings = ChatSettingsController(
      const ChatSettings(
        browser: BrowserDefaults(
          viewport: (width: 640, height: 480, preset: null, aspectRatio: null),
          zoom: 1.25,
          appearance: .dark,
        ),
      ),
    );
    final chat = await showChat(tester, chat: settings);
    chat.session.onBrowserOpen = (_, _) => browserTabOf('t1', state: .idle);
    await chat.openPanel('Browser');
    expect(
      chat.actions,
      contains('browser open  freeform 640x480 dark at 1.25'),
    );
    expect(_serverTabInFront(tester), 't1');
    expectOne(find.text('No preview yet'));
    await chat.togglePanel();
    expectNone(_miniPlayer);

    await chat.togglePanel();
    await listServerTabs(chat, [browserTabOf('t1', url: 'https://a.dev/')]);
    expectNone(find.text('No preview yet'));
    await chat.togglePanel();
    expectOne(_miniPlayer);
    await tap(tester, find.byTooltip('Open preview in right panel'));
    expectNone(_miniPlayer);
    settings.change(settings.value.copyWith(autoShowFloatingPreview: false));
    await chat.togglePanel();
    expectNone(_miniPlayer);
  });

  testWidgets('a tab of the agent host’s browser opens again as a duplicate '
      'and in the default browser', (tester) async {
    final chat = await showChat(tester);
    final browsed = recordOpens();
    await listServerTabs(chat, [
      browserTabOf('t1', url: 'https://a.dev/', title: 'Shop'),
    ]);
    await chat.togglePanel();
    await tap(tester, find.text('Shop'));
    await tap(tester, find.byTooltip('Open in system browser'));
    expect(browsed, ['https://a.dev/']);
    await tap(tester, find.text('Shop'), buttons: kSecondaryButton);
    await tap(tester, find.text('Duplicate'));
    expect(chat.actions, contains(startsWith('browser open https://a.dev/')));
    expect(_serverTabInFront(tester), 'opened');
  });

  testWidgets('a web link of the chat opens in the default browser and a local '
      'address in the agent host’s, unless ⌘ is held', (tester) async {
    final browsed = _recordBrowse();
    ChatMarkdown.read = (text) => [
      linkTo(_page, 'Docs'),
      linkTo(_local, 'App'),
    ];
    final chat = await showChat(
      tester,
      transcript: [
        userMessage(1, 'Go'),
        chatItem(item(2, .assistantMessage, ended: true), 1, 'Both'),
      ],
    );
    Future<void> follow(String text) async {
      await tester.tapOnText(find.textRange.ofSubstring(text));
      await tester.pumpAndSettle();
    }

    await follow('Docs');
    expect(browsed, [_page]);
    expect(chat.actions, isNot(contains(startsWith('browser open'))));

    await tester.sendKeyDownEvent(.metaLeft);
    await follow('App');
    await tester.sendKeyUpEvent(.metaLeft);
    expect(browsed, [_page, _local]);
    expect(chat.actions, isNot(contains(startsWith('browser open'))));

    await follow('App');
    expect(browsed, [_page, _local]);
    expect(chat.actions, contains(startsWith('browser open $_local')));
    expect(_serverTabInFront(tester), 'opened');
  });

  testWidgets('a local address of another agent host never opens this '
      'computer’s', (tester) async {
    final browsed = _recordBrowse();
    final chat = await showChat(tester);
    await chat.state.addHost('studio', FakeAgentHost()..environment = 'studio');
    await chat.state.openThread('thread-1', address: 'studio', root: acmeRoot);
    await tester.pumpAndSettle();
    final session = chat.state.thread.session! as FakeSession;
    await tester.sendKeyDownEvent(.metaLeft);
    await Links.open(_local);
    await tester.sendKeyUpEvent(.metaLeft);
    await tester.pumpAndSettle();
    expect(session.calls, contains(startsWith('browser open $_local')));
    expect(browsed, isEmpty);

    session.browserError = 'T3 is too old';
    await Links.open(_local);
    await tester.pumpAndSettle();
    expect(chat.state.notices.value.last.text, contains('T3 is too old'));
    expect(browsed, isEmpty);
  });

  testWidgets('a local server opens in the agent host’s browser, from the card '
      'and from an empty tab once the person has control', (tester) async {
    final chat = await showChat(
      tester,
      prepare: (host) => host.session.serverList = [serverOf(5173)],
    );
    final row = find.text('localhost:5173');
    await tap(tester, row);
    expect(
      chat.actions,
      contains(startsWith('browser open http://localhost:5173')),
    );

    await listServerTabs(chat, [browserTabOf('t1', state: .idle)]);
    await tap(tester, chat.tab('Browser'));
    final choice = find.descendant(
      of: find.byType(ServerBrowserTab),
      matching: row,
    );
    await tap(tester, choice);
    expect(chat.state.notices.value.last.text, serverTakeControl);
    chat.session.browserViews.values.last.add(_viewMessage(_youControl));
    await tester.pumpAndSettle();
    await tap(tester, choice);
    expect(chat.session.browserInputs.last, {
      'type': 'navigate',
      'url': 'http://localhost:5173',
    });
  });
}
