import 'dart:async';
import 'dart:convert';

import 'package:flutter/gestures.dart' show kSecondaryButton;
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/composer.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/agent/browser_tab.dart';
import 'package:liquid/src/agent/chat_settings.dart';
import 'package:liquid/src/agent/composer_attachments.dart';
import 'package:liquid/src/agent/right_panels.dart'
    show popupLimit, popupLimitText;
import 'package:liquid/src/agent/server_browser_tab.dart';
import 'package:liquid/src/agent/session_menus.dart' show openerOf;
import 'package:liquid/src/agent/tabs/sliding_tabs.dart';
import 'package:liquid/src/browser/browser_defaults.dart';
import 'package:liquid/src/browser/browser_engine.dart';
import 'package:liquid/src/rust/api/browser.dart';
import 'package:liquid/src/rust/api/events.dart';
import 'package:liquid/src/rust/api/markdown.dart';
import 'package:liquid/src/rust/api/section.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/theme/icons.dart';
import 'package:liquid/src/workspace/markdown_view.dart';
import 'package:liquid/src/workspace/section/section_links.dart';

import 'chat_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';

const _page = 'https://example.com';
final _chip = find.text('Make this larger.');
final _miniPlayer = find.byKey(const Key('browser mini player'));
final _serverStatus = find.byKey(const Key('server browser status'));

BridgePasted _linkTo(String url, String text) => BridgePasted(
  kind: BridgePastedKind.paragraph,
  paragraph: BridgeParagraph(
    id: '',
    style: BridgeTextStyle.paragraph,
    indent: 0,
    runs: [
      BridgeRun(
        text: text,
        marks: [BridgeMark(kind: BridgeMarkKind.link, url: url)],
      ),
    ],
  ),
  language: '',
  text: '',
);

BridgeBrowserViewItem _viewMessage(Map<String, Object?> json) =>
    BridgeBrowserViewItem(
      kind: BridgeBrowserViewKind.message,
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

String _serverTabInFront(WidgetTester tester) =>
    tester.widget<ServerBrowserTab>(find.byType(ServerBrowserTab)).tab.tab;

void main() {
  setUp(readPlainMarkdown);

  bool uploaded(ChatBench chat) =>
      chat.host.calls.any((call) => call.startsWith('upload '));

  Future<void> listServerTabs(
    ChatBench chat,
    List<BridgeServerBrowserTab> tabs,
  ) async {
    chat.session.browserTabUpdates.add(tabs);
    await chat.tester.pumpAndSettle();
  }

  testWidgets('⌘L in the Browser selects its address, as T3’s does, and '
      'elsewhere focuses the composer', (tester) async {
    final chat = await showChat(tester);
    await chat.openPanel('Browser');
    await chat.browseTo('example.com');
    await tap(tester, find.byKey(const Key('browser annotate')));
    await chat.press(LogicalKeyboardKey.keyL);
    final address = tester.widget<TextField>(ChatBench.address);
    expect(address.focusNode!.hasFocus, isTrue);
    expect(address.controller!.selection.extentOffset, chat.addressText.length);
    address.focusNode!.unfocus();
    await tester.pumpAndSettle();
    await chat.press(LogicalKeyboardKey.keyL);
    expect(chat.composerFocused, isTrue);
  });

  testWidgets('each thread has its own Browser page, which ends when the '
      'thread is deleted or archived and drops late reports', (tester) async {
    final chat = await showTwoThreads(tester);
    final first = chat.session;
    await chat.openPanel('Browser');
    await chat.browseTo('example.com');
    expect(chat.engines.single.loads, [Uri.parse(_page)]);

    final second = FakeSession(id: 'thread-2');
    await chat.pick('Add tests', second);
    await chat.openPanel('Browser');
    expect(chat.addressText, isEmpty);
    await chat.browseTo('example.org');
    final archived = chat.engines.last;
    await chat.pick('Fix login', first);
    expect(chat.addressText, _page);

    final listed = chat.state.listedThread('thread-2', chat.state.thread.host)!;
    await chat.state.archive(listed, archived: true);
    await tester.pumpAndSettle();
    expect(archived.disposed, isTrue);

    await chat.state.archive(listed, archived: false);
    await chat.open('thread-2');
    await chat.openPanel('Browser');
    await chat.browseTo('example.org');
    final deleted = chat.engines.last;
    expect(deleted, isNot(same(archived)));
    await chat.state.delete(chat.state.thread.listed!, worktree: false);
    await tester.pumpAndSettle();
    expect(deleted.disposed, isTrue);
    expect(
      () => deleted.navigated(
        BrowserStatus(url: Uri.parse('https://late.example'), loading: true),
      ),
      returnsNormally,
    );

    await tester.pumpWidget(const SizedBox());
    expect(chat.engines.first.disposed, isTrue);
  });

  testWidgets('archiving the thread on screen keeps its Browser page', (
    tester,
  ) async {
    final chat = await showTwoThreads(tester);
    await chat.openPanel('Browser');
    await chat.browseTo('example.com');
    chat.engines.last.navigated(BrowserStatus(url: Uri.parse(_page)));
    await tester.pump();
    await chat.state.archive(chat.state.thread.listed!, archived: true);
    await tester.pumpAndSettle();
    expect(chat.engines.last.disposed, isFalse);
    expect(chat.addressText, _page);
  });

  testWidgets('a draft’s Browser page and chip move to the thread the draft '
      'starts', (tester) async {
    final chat = await showTwoThreads(tester);
    await chat.startDraft();
    await chat.attachPick('Make this larger.');
    chat.engines.last.navigated(BrowserStatus(url: Uri.parse(_page)));
    await tester.pump();
    expect(await chat.state.thread.send('Start it.'), isTrue);
    await tester.pumpAndSettle();
    expect(chat.addressText, _page);
    expect(chat.engines, hasLength(1));
    expectOne(_chip);
  });

  testWidgets('a picked element makes a chip above the text field, which keeps '
      'its height; removing the chip takes its screenshot with it', (
    tester,
  ) async {
    final chat = await showChat(tester);
    final height = tester.getSize(chat.composer).height;
    await chat.attachPick('Make this larger.');
    expectOne(_chip);
    expect(tester.getSize(chat.composer).height, height);
    await tap(tester, find.byTooltip('Remove annotation'));
    expectNone(_chip);
    await chat.submit('Please fix it');
    expect(chat.actions, contains('send Please fix it'));
    expect(uploaded(chat), isFalse);
  });

  testWidgets('a chip and its screenshot stay with their thread', (
    tester,
  ) async {
    final chat = await showTwoThreads(tester);
    await chat.attachPick('Make this larger.');
    final first = chat.session;
    await chat.pick('Add tests', FakeSession(id: 'thread-2'));
    expectNone(_chip);
    await chat.submit('Please fix it');
    expect(chat.actions, contains('send Please fix it'));
    expect(chat.session.previewAnnotations, isEmpty);
    expect(uploaded(chat), isFalse);

    await chat.pick('Fix login', first);
    expectOne(_chip);
    await chat.submit();
    expect(chat.actions.last, 'send $attachmentOnlyPrompt attachments=att-1');
    expect(chat.host.calls, contains(startsWith('upload preview-annotation-')));
  });

  testWidgets('a sent chip leaves the composer at once, and a send that fails '
      'discards its screenshot and brings it back', (tester) async {
    final chat = await showChat(tester);
    await chat.attachPick('Make this larger.');
    final sending = chat.session.gates['send'] = Completer<void>();
    chat.session.sendError = StateError('offline');
    await chat.submit('Please fix it');
    expectNone(_chip);
    sending.complete();
    await tester.pumpAndSettle();
    expect(chat.host.discarded, ['att-1']);
    expectOne(_chip);

    chat.session.sendError = null;
    await chat.submit();
    expect(chat.actions, contains('send Please fix it attachments=att-2'));
    expectNone(_chip);
  });

  testWidgets('Cmd-Enter in the comment box sends the annotation at once with '
      'the composer text, under the name of its screenshot', (tester) async {
    final chat = await showChat(tester);
    await chat.type('Please fix it');
    await chat.pickElement('Make this larger.');
    await chat.press(LogicalKeyboardKey.enter);
    expect(chat.actions, contains('send Please fix it attachments=att-1'));
    final sent = chat.session.previewAnnotations.single;
    expect(sent.comment, 'Make this larger.');
    expect(
      chat.host.calls,
      contains(startsWith('upload ${sent.screenshot} image image/png')),
    );
    expectNone(_chip);
  });

  testWidgets('Cmd-Enter in the comment box while a queued message is edited '
      'keeps the queued message and the annotation', (tester) async {
    final chat = await showChat(
      tester,
      transcript: [userMessage(1, 'Run the build')],
      turns: [runningTurn(1), queuedTurn(2, 'Add a test')],
    );
    await tap(tester, find.byTooltip('Edit in the composer'));
    await chat.pickElement('Make this larger.');
    await chat.press(LogicalKeyboardKey.enter);
    expect(chat.actions, isNot(contains(startsWith('edit '))));
    expectOne(find.text(browserAnnotationsWhileEditing));
    await tap(tester, find.text('Cancel'));
    expectOne(_chip);
  });

  testWidgets('T3’s server browser tabs sit after the Browser tab, titled like '
      'T3’s, and close there', (tester) async {
    final chat = await showChat(tester);
    await chat.openPanel('Browser');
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
    await tap(tester, chat.tab('Browser'));
    expectOne(ChatBench.address);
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
    await chat.openPanel('Browser');
    await listServerTabs(chat, [other, opener]);
    await tap(tester, find.text('Shop'));
    final view = chat.session.browserViews.values.last;
    view.add(_viewMessage(_youControl));
    await tester.pumpAndSettle();
    await tap(tester, find.byKey(const Key('server browser frame')));
    await key(tester, LogicalKeyboardKey.keyQ);
    view.add(_viewMessage({'type': 'popup', 'tabId': 't2'}));
    await tester.pumpAndSettle();
    await listServerTabs(chat, [other, opener, popup]);
    expect(_serverTabInFront(tester), 't2');
    await listServerTabs(chat, [other, opener]);
    expect(_serverTabInFront(tester), 't1');
  });

  testWidgets('a page’s popup opens as a tab beside it, five at most, and '
      'the person hears where a download went', (tester) async {
    final chat = await showChat(tester);
    await chat.openPanel('Browser');
    await chat.browseTo('a.dev');
    final opener = chat.engines.single;
    List<String> open() => tester
        .widget<SlidingTabs<String>>(find.byType(SlidingTabs<String>))
        .all
        .toList();
    opener.popup('https://a.dev/1');
    await tester.pumpAndSettle();
    expect(open(), hasLength(2));
    expect(chat.engines.last.loads, [Uri.parse('https://a.dev/1')]);
    for (var number = 2; number <= 6; number++) {
      opener.popup('https://a.dev/$number');
    }
    await tester.pumpAndSettle();
    expect(open(), hasLength(6));
    expect(chat.state.notices.value.last.text, popupLimitText);
    BrowserDownloads.end(const BrowserSaved('/Users/ana/Downloads/a.zip'));
    await tester.pumpAndSettle();
    expect(
      chat.state.notices.value.last.text,
      'Saved to /Users/ana/Downloads/a.zip',
    );
  });

  testWidgets('a sign-in window is no tab but counts with them, and a page '
      'that closes itself returns to its opener', (tester) async {
    final chat = await showChat(tester);
    await chat.openPanel('Browser');
    await chat.browseTo('a.dev');
    final opener = chat.engines.single;
    List<String> open() => tester
        .widget<SlidingTabs<String>>(find.byType(SlidingTabs<String>))
        .all
        .toList();
    for (var number = 1; number <= popupLimit; number++) {
      final popup = opener.popup('https://id.dev/$number', window: true);
      expect(popup.place, BrowserPlace.window);
    }
    await tester.pumpAndSettle();
    expect(open(), hasLength(1));
    expect(chat.engines, hasLength(1));
    expect(opener.popup('https://id.dev/6', window: true).place, isNull);
    expect(opener.popup('https://a.dev/6').place, isNull);
    expect(chat.state.notices.value.last.text, popupLimitText);

    opener.windows--;
    await chat.openPanel('Diff');
    await tap(tester, chat.tab('a.dev'));
    expect(opener.popup(null).place, BrowserPlace.tab);
    await tester.pumpAndSettle();
    expect(open(), hasLength(3));
    expect(chat.engines.last.loads, isEmpty);
    expect(chat.addressText, 'about:blank');
    chat.engines.last.ask(const BrowserLeft());
    await tester.pumpAndSettle();
    expect(open(), hasLength(2));
    expect(chat.addressText, contains('a.dev'));
    expect(chat.engines.last.disposed, isTrue);
  });

  testWidgets('a page in the background that asks marks its tab and leaves the '
      'keyboard where it is', (tester) async {
    final chat = await showChat(tester);
    await chat.openPanel('Browser');
    await chat.browseTo('a.dev');
    final page = chat.engines.single;
    await chat.openPanel('Diff');
    final focus = FocusManager.instance.primaryFocus;
    final dialog = BrowserDialog(
      kind: BrowserDialogKind.alert,
      host: 'a.dev',
      text: 'Hello',
      focused: true,
    );
    page.ask(dialog);
    await tester.pumpAndSettle();
    final mark = find.descendant(
      of: find.byType(SlidingTabs<String>),
      matching: find.byIcon(LucideIcons.bell),
    );
    expectOne(mark);
    expectNone(find.text('Hello'));
    expect(FocusManager.instance.primaryFocus, same(focus));
    await tap(tester, chat.tab('a.dev'));
    await tap(tester, find.text('OK'));
    expect((await dialog.answered).accept, isTrue);
    expectNone(mark);
  });

  testWidgets('a page that asks while the right panel is hidden marks the '
      'panel’s button until it is answered', (tester) async {
    final chat = await showChat(tester);
    await chat.openPanel('Browser');
    await chat.browseTo('a.dev');
    final page = chat.engines.single;
    await chat.openPanel('Diff');
    final toggle = find.byKey(const Key('right panel toggle'));
    final mark = find.descendant(
      of: toggle,
      matching: find.byIcon(LucideIcons.bell),
    );
    final label = find.bySemanticsLabel('Toggle right panel, asks you');
    final dialog = BrowserDialog(
      kind: BrowserDialogKind.confirm,
      host: 'a.dev',
      text: 'Go on?',
    );
    page.ask(dialog);
    await tester.pumpAndSettle();
    expectNone(mark);
    await chat.togglePanel();
    await tester.pumpAndSettle();
    expectOne(mark);
    expectOne(label);

    await tap(tester, toggle);
    expectNone(mark);
    await tap(tester, chat.tab('a.dev'));
    expectOne(find.text('Go on?'));
    await chat.togglePanel();
    await tester.pumpAndSettle();
    expectOne(_miniPlayer);
    expectOne(find.text('Go on?'));
    expectNone(mark);
    await tap(tester, find.byTooltip('Close floating preview'));
    expectOne(mark);
    dialog.answer(accept: false);
    await tester.pumpAndSettle();
    expectNone(mark);
    expectNone(label);
  });

  testWidgets('an Incognito page names its profile, passes it on, moves to no '
      'other browser and leaves no trace in Recently used', (tester) async {
    final chat = await showChat(tester);
    await chat.openBrowserIn('Incognito');
    await chat.browseTo('secret.dev');
    final page = chat.engines.single
      ..finished(BrowserStatus(url: Uri.parse('https://secret.dev/')));
    await tester.pumpAndSettle();
    final badge = find.byKey(const Key('browser profile'));
    expectOne(find.descendant(of: badge, matching: find.text('Incognito')));
    await tap(tester, find.byKey(const Key('browser menu')));
    expectOne(find.text('Profile: Incognito'));
    expectNone(find.text(openInServerBrowser));
    await key(tester, LogicalKeyboardKey.escape);

    page.popup('https://secret.dev/2');
    await tester.pumpAndSettle();
    expectOne(find.descendant(of: badge, matching: find.text('Incognito')));
    await tap(tester, chat.tab('secret.dev').first, buttons: kSecondaryButton);
    await tap(tester, find.text('Duplicate'));
    expect(chat.engines.last.profile, 'incognito');

    await chat.openPanel('Browser');
    expect(chat.addressText, isEmpty);
    expectNone(badge);
    expectNone(find.textContaining('secret.dev/'));
  });

  testWidgets('a page on the web opens nothing on a remote agent host, and '
      'the preview in use stays', (tester) async {
    final chat = await showChat(tester);
    await chat.state.addHost('studio', FakeAgentHost()..environment = 'studio');
    await chat.state.openThread('thread-1', address: 'studio', root: acmeRoot);
    await tester.pumpAndSettle();
    await chat.openPanel('Browser');
    await chat.browseTo('a.dev');
    final page = chat.engines.last
      ..navigated(BrowserStatus(url: Uri.parse('https://a.dev/')))
      ..popup('http://localhost:9200/');
    expect(page.popup('http://localhost:9200/', window: true).place, isNull);
    await tester.pumpAndSettle();
    expect(chat.engines.last, same(page));
    expect(chat.actions, isNot(contains(startsWith('preview '))));
    expect(chat.state.notices.value.last.text, contains('localhost:9200'));
    page.navigated(BrowserStatus(url: Uri.parse('http://localhost:3000/')));
    final web = page.popup(
      'http://localhost:3000/help',
      asking: 'https://a.dev/',
    );
    expect(web.place, isNull);
    final own = page.popup('http://localhost:3000/help');
    expect((own.remote, own.relayPort), (true, null));
    await tester.pumpAndSettle();
    expect(chat.engines.last, isNot(same(page)));
    chat.engines.last.ask(BrowserRefused(Uri.parse('http://localhost:7000/')));
    expect(chat.state.notices.value.last.text, contains('localhost:7000'));
  });

  testWidgets('a relayed page’s popup to its own port opens, and one to '
      'another port waits for Open, also in a duplicate', (tester) async {
    final chat = await showChat(tester);
    await chat.state.addHost('studio', FakeAgentHost()..environment = 'studio');
    await chat.state.openThread('thread-1', address: 'studio', root: acmeRoot);
    await tester.pumpAndSettle();
    final session = chat.state.thread.session! as FakeSession;
    List<String> relays() => [
      for (final call in session.calls)
        if (call.startsWith('preview open')) call,
    ];
    await chat.openPanel('Browser');
    await chat.browseTo('localhost:3000');
    final page = chat.engines.last;
    page.popup('http://localhost:3000/help');
    await tester.pumpAndSettle();
    expect(chat.engines.last.loads, [Uri.parse('http://localhost:3000/help')]);
    expect(relays(), ['preview open 3000', 'preview open 3000']);

    final signIn = page.popup('https://id.dev/', window: true);
    expect(signIn.place, BrowserPlace.window);
    expect((signIn.remote, signIn.relayPort), (true, 3000));
    expect(
      page.popup('http://localhost:3000/in', window: true).place,
      BrowserPlace.window,
    );
    expect(
      page.popup('http://localhost:9200/', window: true).place,
      BrowserPlace.tab,
    );
    await tester.pumpAndSettle();
    expect(chat.engines.last.loads, isEmpty);
    expect(chat.addressText, 'http://localhost:9200/');
    await tap(tester, chat.tab('localhost:9200'), buttons: kSecondaryButton);
    await tap(tester, find.text('Duplicate'));
    expect(chat.engines.last.loads, isEmpty);
    expect(chat.engines.last.reach, (port: 3000));
    expect(relays(), hasLength(2));
    await tap(tester, find.text('Open'));
    expect(relays().last, 'preview open 9200');
  });

  testWidgets('a page whose entry has no part in its tab’s relay cannot use '
      'it through a new window or tab', (tester) async {
    final chat = await showChat(tester);
    await chat.state.addHost('studio', FakeAgentHost()..environment = 'studio');
    await chat.state.openThread('thread-1', address: 'studio', root: acmeRoot);
    await tester.pumpAndSettle();
    await chat.openPanel('Browser');
    await chat.browseTo('localhost:3000');
    final page = chat.engines.last;
    for (final window in [true, false]) {
      final popup = page.popup(
        'http://localhost:3000/in',
        window: window,
        relayPort: 5173,
      );
      expect(popup.place, BrowserPlace.tab);
      await tester.pumpAndSettle();
      expect(chat.engines.last, isNot(same(page)));
      expect(chat.engines.last.loads, isEmpty);
    }
    expectOne(find.text('Open'));
  });

  testWidgets('a duplicate gets the port of the address it shows, not of the '
      'page still behind it', (tester) async {
    final chat = await showChat(tester);
    await chat.state.addHost('studio', FakeAgentHost()..environment = 'studio');
    await chat.state.openThread('thread-1', address: 'studio', root: acmeRoot);
    await tester.pumpAndSettle();
    await chat.openPanel('Browser');
    await chat.browseTo('localhost:3000');
    chat.engines.last.popup('http://localhost:3000/help');
    await tester.pumpAndSettle();
    final opened = chat.engines.last..reach = (port: 3000);
    opened.navigated(
      BrowserStatus(url: Uri.parse('http://localhost:3000/help')),
    );
    await tester.pumpAndSettle();
    (chat.state.thread.session! as FakeSession).failures['preview open'] =
        'Port 9200 is taken';
    await chat.browseTo('localhost:9200');
    expect(opened.loads, hasLength(1));
    final at = chat.addressText;
    expect(at, contains('localhost:9200'));
    await tap(
      tester,
      chat.tab('localhost:3000').last,
      buttons: kSecondaryButton,
    );
    await tap(tester, find.text('Duplicate'));
    expect(chat.addressText, at);
    expect(chat.engines.last, isNot(same(opened)));
    expect(chat.engines.last.reach, (port: 9200));
  });

  testWidgets('a server page’s sign-in opens in this computer’s browser only '
      'where this computer reaches the page', (tester) async {
    final chat = await showChat(tester);
    bool opens(String url) => openerOf(chat.state, Uri.parse(url)) != null;
    expect(opens('https://a.dev/'), isTrue);
    expect(opens('http://localhost:3000/'), isTrue);
    expect(opens('http://a.dev/'), isFalse);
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
    await chat.openPanel('Browser');
    await listServerTabs(chat, [opener]);
    await tap(tester, find.text('Shop'));
    await tap(tester, find.byTooltip('Float preview over chat'));
    expectOne(_miniPlayer);
    final view = chat.session.browserViews.values.last;
    view.add(_viewMessage(_youControl));
    await tester.pumpAndSettle();
    await tap(tester, find.byKey(const Key('server browser frame')));
    await key(tester, LogicalKeyboardKey.keyQ);
    view.add(_viewMessage({'type': 'popup', 'tabId': 't2'}));
    await listServerTabs(chat, [opener, popup]);
    await chat.togglePanel();
    expect(_serverTabInFront(tester), 't1');
    expectOne(_miniPlayer);
    await listServerTabs(chat, [opener]);
    expectNone(_miniPlayer);
  });

  testWidgets('closing the panel floats the page in front as T3’s does, '
      'unless Auto-show floating preview is off', (tester) async {
    final settings = ChatSettingsController();
    final chat = await showChat(tester, chat: settings);
    await chat.openPanel('Browser');
    await chat.togglePanel();
    expectNone(_miniPlayer);
    await chat.togglePanel();
    await chat.browseTo('localhost:3000');
    await chat.togglePanel();
    expectOne(_miniPlayer);
    await tap(tester, find.byTooltip('Open preview in right panel'));
    expectNone(_miniPlayer);
    settings.change(settings.value.copyWith(autoShowFloatingPreview: false));
    await chat.togglePanel();
    expectNone(_miniPlayer);
  });

  testWidgets('the Browser page moves to the agent host’s browser and back to '
      'this computer', (tester) async {
    final chat = await showChat(tester);
    await chat.openPanel('Browser');
    await chat.browseTo('localhost:3000');
    final here = Uri.parse('http://localhost:3000');
    chat.engines.single.navigated(BrowserStatus(url: here));
    await tester.pump();
    chat.session.onBrowserOpen = (url, _) =>
        browserTabOf('t9', url: url, title: 'App');
    await tap(tester, find.byKey(const Key('browser menu')));
    await tap(tester, find.text(openInServerBrowser));
    expect(chat.actions, contains('browser open $here system at 1.0'));
    expectOne(_serverStatus);
    expect(chat.engines.single.disposed, isTrue);

    await tap(tester, find.byKey(const Key('server browser menu')));
    await tap(tester, find.text(openOnThisComputer));
    expect(chat.engines.last.loads, [here]);
    expect(chat.actions, contains('browser close t9'));
    expectOne(ChatBench.address);
  });

  testWidgets('a link of the chat opens where the setting says, and with ⌘ '
      'always in the default browser', (tester) async {
    final browsed = <String>[];
    final browse = Links.browse;
    Links.browse = (url) async => browsed.add(url);
    addTearDown(() => Links.browse = browse);
    ChatMarkdown.read = (text) => [_linkTo(_page, text)];
    final settings = ChatSettingsController(const ChatSettings());
    final chat = await showChat(
      tester,
      chat: settings,
      transcript: [
        userMessage(1, 'Go'),
        chatItem(
          item(2, BridgeItemKind.assistantMessage, ended: true),
          1,
          'Docs',
        ),
      ],
    );
    final link = find.textRange.ofSubstring('Docs');
    await tester.tapOnText(link);
    await tester.pumpAndSettle();
    expect(browsed, [_page]);
    expect(chat.engines, isEmpty);

    settings.change(
      settings.value.copyWith(
        browser: const BrowserDefaults(openLinksInApp: true),
      ),
    );
    await tester.tapOnText(link);
    await tester.pumpAndSettle();
    expect(browsed, hasLength(1));
    expect(chat.addressText, _page);
    expect(chat.engines.single.loads, [Uri.parse(_page)]);

    await tester.sendKeyDownEvent(LogicalKeyboardKey.metaLeft);
    await tester.tapOnText(link);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.metaLeft);
    await tester.pumpAndSettle();
    expect(browsed, [_page, _page]);
    expect(chat.engines.single.loads, hasLength(1));
  });

  testWidgets('the address bar searches with the chosen engine and the device '
      'toolbar opens at the chosen size', (tester) async {
    final chat = await showChat(
      tester,
      chat: ChatSettingsController(
        const ChatSettings(
          browser: BrowserDefaults(
            search: SearchEngine.ecosia,
            viewport: (
              width: 640,
              height: 480,
              preset: null,
              aspectRatio: null,
            ),
          ),
        ),
      ),
    );
    await chat.openPanel('Browser');
    expectOne(find.byKey(const Key('browser device toolbar')));
    await chat.browseTo('two words');
    expect(chat.engines.single.loads, [
      Uri.parse('https://www.ecosia.org/search?q=two%20words'),
    ]);
  });
}
