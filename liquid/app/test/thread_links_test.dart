import 'dart:async';
import 'dart:ui';

import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/shell.dart';
import 'package:liquid/src/agent/status_bar.dart';
import 'package:liquid/src/agent/tabs/tab_strip.dart';
import 'package:liquid/src/agent/thread_link_opener.dart';
import 'package:liquid/src/browser/browser_engine.dart';
import 'package:liquid/src/diff/diff_model.dart';
import 'package:liquid/src/links/incoming_links.dart';
import 'package:liquid/src/links/thread_link.dart';
import 'package:liquid/src/rust/api/events.dart';
import 'package:liquid/src/rust/api/thread.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/workspace/markdown_view.dart';
import 'package:liquid/src/workspace/section/section_links.dart';

import 'chat_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';
import 'page_kit.dart';

String linkTo(String environment, String thread, [String? message]) =>
    threadLinkOf((environment: environment, thread: thread, message: message))!;

BridgeTranscriptItem prompt(int turn, String text) => chatItem(
  item(
    turn * 10 + 1,
    BridgeItemKind.userMessage,
    ended: true,
    messageId: 'prompt-$turn',
  ),
  turn,
  text,
);

void main() {
  setUp(() => ChatMarkdown.read = fakeMarkdown);
  tearDown(() => askedLink.value = null);

  test('a thread link carries ids only and reads back', () {
    for (final link in [
      (environment: 'env-1', thread: 'one', message: null),
      (environment: 'env-1', thread: 'mcp:launch:0a1b', message: 'run_1.2'),
    ]) {
      final text = threadLinkOf(link)!;
      expect(text, startsWith('liquid://thread/env-1/'));
      expect(parseThreadLink(text), link);
    }
    for (final id in ['', 'a b', 'a/b', '../a', 'ü', 'a' * 201, 'a%2Fb']) {
      expect(
        threadLinkOf((environment: 'env-1', thread: id, message: null)),
        isNull,
      );
    }
  });

  test('anything but a plain thread link is refused', () {
    for (final text in [
      '',
      'liquid://',
      'liquid://thread/',
      'liquid://thread/env-1',
      'liquid://thread/env-1/',
      'liquid://thread/env-1/one/',
      'liquid://thread/env-1/one/two/three',
      'liquid://thread/env-1/one?send=hello',
      'liquid://thread/env-1/one#approve',
      'liquid://thread/env-1/one%2Ftwo',
      'liquid://thread/env-1/one%00',
      'liquid://thread/env-1/one two',
      'liquid://thread/env-1/one\n',
      'liquid://user@thread/env-1/one',
      'liquid://thread:80/env-1/one',
      'liquid://host/https://example.com',
      'liquid://page/abc',
      'https://example.com/thread/env-1/one',
      'liquid://thread/env-1/${'a' * 201}',
      'liquid://thread/env-1/one/${'a' * 2000}',
    ]) {
      expect(parseThreadLink(text), isNull, reason: text);
    }
  });

  Future<ChatBench> show(
    WidgetTester tester, {
    List<BridgeTranscriptItem> transcript = const [],
    void Function(FakeAgentHost host)? prepare,
  }) => showChat(
    tester,
    open: 'one',
    prepare: prepare,
    transcript: transcript,
    threads: [
      threadOf('one', title: 'Fix login'),
      threadOf('two', title: 'Write docs'),
    ],
  );

  Future<void> ask(WidgetTester tester, String link) async {
    askedLink.value = link;
    await tester.pumpAndSettle();
  }

  testWidgets('a link opens its thread in a tab of its own and does nothing '
      'else', (tester) async {
    final sessions = {
      'one': FakeSession()..sessionTitle = 'Fix login',
      'two': FakeSession()..sessionTitle = 'Write docs',
    };
    final bench = await show(
      tester,
      prepare: (host) => host.sessions.addAll(sessions),
    );
    final before = bench.host.calls.toList();
    await ask(tester, linkTo(bench.host.environment, 'two'));
    expect(bench.state.thread.key.thread, 'two');
    expect(inside(find.byType(TabStrip), find.text('Fix login')), findsOne);
    expect(inside(find.byType(TabStrip), find.text('Write docs')), findsOne);
    expect(ChatBench.actionsOf(sessions['two']!), isEmpty);
    expect(bench.host.calls.skip(before.length), ['open two']);
    expect(askedLink.value, isNull);

    await ask(tester, linkTo(bench.host.environment, 'one'));
    expect(bench.state.thread.key.thread, 'one');
    expect(inside(find.byType(TabStrip), find.text('Fix login')), findsOne);
  });

  final composer = find.byKey(const Key('composer'));

  FocusNode composerFocus(WidgetTester tester) => tester
      .widget<EditableText>(inside(composer, find.byType(EditableText)))
      .focusNode;

  Future<SessionState> showWaiting(WidgetTester tester) async {
    final state = SessionState(null);
    addTearDown(state.dispose);
    await state.addHost(
      'studio',
      FakeAgentHost()
        ..environment = 'env-studio'
        ..threadList = [
          threadOf('one', title: 'Fix login'),
          threadOf('two', title: 'Write docs'),
        ],
    );
    await state.openListed(
      state.recent.value.firstWhere((listed) => listed.thread.id == 'one'),
    );
    await pumpApp(
      tester,
      AgentShell(state: state, parseDiff: parsePatch),
      size: const Size(1200, 900),
    );
    askedLink.value = linkTo('env-late', 'late');
    await tester.pump();
    expect(state.notice.value!.text, contains('Waiting for the agent host'));
    return state;
  }

  Future<void> answerLate(WidgetTester tester, SessionState state) async {
    await state.addHost(
      null,
      FakeAgentHost()
        ..environment = 'env-late'
        ..threadList = [threadOf('late', title: 'Nightly')],
    );
    await tester.pumpAndSettle();
  }

  const late = (environment: 'env-late', thread: 'late');

  testWidgets('a link nobody acted on since says it waits and opens once its '
      'host answers', (tester) async {
    final state = await showWaiting(tester);
    await tester.pump(const Duration(seconds: 2));
    await answerLate(tester, state);
    expect(state.thread.key, late);
    expect(state.notices.value, isEmpty);
  });

  testWidgets('a link that started Liquid opens once its host answers', (
    tester,
  ) async {
    final state = SessionState(null);
    addTearDown(state.dispose);
    askedLink.value = linkTo('env-late', 'late');
    await pumpApp(
      tester,
      AgentShell(state: state, parseDiff: parsePatch),
      size: const Size(1200, 900),
    );
    expect(state.notice.value!.text, contains('Waiting for the agent host'));
    await answerLate(tester, state);
    expect(state.thread.key, late);
  });

  for (final (what, act) in <(String, Future<void> Function(WidgetTester))>[
    (
      'something is typed',
      (tester) => tester.enterText(composer, 'Write this down'),
    ),
    ('a key is pressed', (tester) => key(tester, LogicalKeyboardKey.keyA)),
    (
      'another thread is selected',
      (tester) => tap(tester, find.text('Write docs').first),
    ),
    ('three seconds pass', (tester) => tester.pump(linkPatience)),
  ]) {
    testWidgets('once $what, a waiting link only offers its thread', (
      tester,
    ) async {
      final state = await showWaiting(tester);
      await act(tester);
      await tester.pump();
      final before = state.thread.key;
      expect(before.environment, 'env-studio');
      await answerLate(tester, state);
      expect(state.thread.key, before);
      final offer = state.notices.value.single;
      expect(offer.text, contains('Nightly'));
      await tap(tester, find.byKey(const Key('status open')));
      expect(state.thread.key, late);
      expect(state.notices.value, isEmpty);
    });
  }

  testWidgets('an offered thread still opens from the notifications once the '
      'notice has faded', (tester) async {
    final state = await showWaiting(tester);
    await tester.pump(linkPatience);
    await answerLate(tester, state);
    await tester.pump(noticeFade);
    await tester.pumpAndSettle();
    expect(state.notice.value, isNull);
    await tap(tester, find.byKey(const Key('status')));
    await tap(tester, find.textContaining('Nightly').last);
    await tap(tester, find.text('Open'));
    expect(state.thread.key, late);
  });

  testWidgets('a link that comes while a message is written never puts the '
      'caret or the next keys into the other thread', (tester) async {
    final bench = await show(tester);
    await tester.enterText(composer, 'Half a sen');
    expect(composerFocus(tester).hasFocus, isTrue);
    await ask(tester, linkTo(bench.host.environment, 'two'));
    expect(bench.state.thread.key.thread, 'two');
    expect(composerFocus(tester).hasFocus, isFalse);
    expect(tester.testTextInput.hasAnyClients, isFalse);
    await key(tester, LogicalKeyboardKey.enter);
    expect(bench.state.composerDrafts.composer.text, isEmpty);
    expect(bench.actions, isEmpty);
    await ask(tester, linkTo(bench.host.environment, 'one'));
    expect(bench.state.composerDrafts.composer.text, 'Half a sen');

    await tester.enterText(composer, 'Half a sentence');
    await ask(tester, linkTo(bench.host.environment, 'one'));
    expect(composerFocus(tester).hasFocus, isTrue);
  });

  testWidgets('keys pressed while the host looks for the thread turn the link '
      'into an offer', (tester) async {
    final bench = await show(tester);
    bench.host.threadList = [
      ...bench.host.threadList,
      threadOf('new', title: 'Nightly'),
    ];
    final looked = bench.host.gates['threads'] = Completer<void>();
    askedLink.value = linkTo(bench.host.environment, 'new');
    await tester.pump();
    await key(tester, LogicalKeyboardKey.keyA);
    looked.complete();
    await tester.pumpAndSettle();
    expect(bench.state.thread.key.thread, 'one');
    await tap(tester, find.byKey(const Key('status open')));
    expect(bench.state.thread.key.thread, 'new');
  });

  testWidgets('a link to a message shows that message', (tester) async {
    final bench = await show(
      tester,
      transcript: [
        for (var turn = 1; turn <= 30; turn++) ...[
          prompt(turn, 'Question $turn'),
          reply(turn, 'Answer $turn\n\n' * 6),
        ],
      ],
    );
    expectNone(find.text('Question 3').hitTestable());
    await ask(tester, linkTo(bench.host.environment, 'one', 'prompt-3'));
    expectOne(find.text('Question 3').hitTestable());

    await ask(tester, linkTo(bench.host.environment, 'one', 'gone'));
    expect(bench.state.notice.value!.text, contains('message'));
  });

  testWidgets('a link that names nothing here only says so', (tester) async {
    final bench = await show(tester);
    for (final (link, said) in [
      ('liquid://thread/env-1/one?send=hello', 'cannot open this link'),
      (linkTo('env-elsewhere', 'one'), 'not connected'),
      (linkTo(bench.host.environment, 'gone'), 'not on its agent host'),
    ]) {
      bench.state.dismissNotice();
      await ask(tester, link);
      expect(bench.state.notice.value!.text, contains(said));
      expect(bench.state.thread.key.thread, 'one');
    }
  });

  testWidgets('the system hands over a link that came before and those after', (
    tester,
  ) async {
    const channel = MethodChannel('liquid/links');
    final messenger = tester.binding.defaultBinaryMessenger;
    messenger.setMockMethodCallHandler(channel, (call) async => 'before');
    addTearDown(() => messenger.setMockMethodCallHandler(channel, null));
    await followIncomingLinks();
    expect(askedLink.value, 'before');
    await messenger.handlePlatformMessage(
      channel.name,
      channel.codec.encodeMethodCall(const MethodCall('open', 'after')),
      (_) {},
    );
    expect(askedLink.value, 'after');
  });

  testWidgets('Copy link, Copy prompt link and ⌘⇧C copy links that open the '
      'thread, or the message in it', (tester) async {
    final bench = await show(tester, transcript: [prompt(1, 'Fix it')]);
    final environment = bench.host.environment;
    expect(
      await copied(tester, () async {
        await tap(tester, find.byTooltip('Thread menu'));
        await tap(tester, find.text('Copy link'));
      }),
      linkTo(environment, 'one'),
    );
    final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
    await mouse.addPointer(location: Offset.zero);
    addTearDown(mouse.removePointer);
    await mouse.moveTo(tester.getCenter(find.text('Fix it')));
    await tester.pumpAndSettle();
    expect(
      await copied(
        tester,
        () => tap(tester, find.byTooltip('Copy prompt link')),
      ),
      linkTo(environment, 'one', 'prompt-1'),
    );
    expect(
      await copied(
        tester,
        () => bench.press(LogicalKeyboardKey.keyC, shift: true),
      ),
      linkTo(environment, 'one'),
    );
    expect(bench.state.notice.value!.text, 'Thread copied');
  });

  testWidgets('⌘⇧C copies what the right panel shows first', (tester) async {
    final bench = await show(
      tester,
      prepare: (host) => host.session.gitBackend = FakeGit(
        status: gitStatusOf(
          branch: 'feature',
          defaultBranch: false,
          pullRequest: pullRequestOf(),
        ),
      ),
    );
    Future<String?> press() =>
        copied(tester, () => bench.press(LogicalKeyboardKey.keyC, shift: true));
    expect(await press(), pullRequestOf().url);
    expect(bench.state.notice.value!.text, 'PR link copied');
    await bench.press(LogicalKeyboardKey.keyJ, shift: true);
    bench.engines.last.report(
      BrowserStatus(url: Uri.parse('https://example.com/docs')),
    );
    await tester.pumpAndSettle();
    expect(await press(), 'https://example.com/docs');
    expect(bench.state.notice.value!.text, 'Browser URL copied');
  });

  test('a click on a thread link stays in Liquid', () async {
    final browse = Links.browse;
    addTearDown(() => Links.browse = browse);
    final browsed = <String>[];
    Links.browse = (url) async => browsed.add(url);
    await Links.open(linkTo('env-1', 'one'));
    expect(askedLink.value, linkTo('env-1', 'one'));
    expect(browsed, isEmpty);
    expect(pastedAddress(linkTo('env-1', 'one')), isNotNull);
    expect(pastedAddress('liquid://thread/env-1/one?send=x'), isNull);
  });
}
