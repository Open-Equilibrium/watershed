import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/status_bar.dart' show noticeFade;
import 'package:liquid/src/agent/status_bar.dart';
import 'package:liquid/src/agent/tabs/tab_strip.dart';
import 'package:liquid/src/links/incoming_links.dart';
import 'package:liquid/src/links/thread_link.dart';
import 'package:liquid/src/rust/api/thread.dart';
import 'package:liquid/src/workspace/section/section_links.dart';

import 'chat_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';

String linkTo(String environment, String thread, [String? message]) =>
    threadLinkOf((environment: environment, thread: thread, message: message))!;

BridgeTranscriptItem prompt(int turn, String text) => chatItem(
  item(turn * 10 + 1, .userMessage, ended: true, messageId: 'prompt-$turn'),
  turn,
  text,
);

void main() {
  setUp(readPlainMarkdown);
  tearDown(() => askedLink.value = null);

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
    expect(pastedAddress('liquid://thread/env-1/one?send=x'), isNull);
    expect(
      threadLinkOf((environment: 'env-1', thread: '../a', message: null)),
      isNull,
    );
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
    await bench.type('Half a sen');
    final before = bench.host.calls.toList();
    await ask(tester, linkTo(bench.host.environment, 'two'));
    expect(bench.state.thread.key.thread, 'two');
    expect(bench.composerFocused, isFalse);
    expect(inside(find.byType(TabStrip), find.text('Fix login')), findsOne);
    expect(inside(find.byType(TabStrip), find.text('Write docs')), findsOne);
    expect(ChatBench.actionsOf(sessions['two']!), isEmpty);
    expect(bench.host.calls.skip(before.length), ['open two']);
    expect(askedLink.value, isNull);

    await ask(tester, linkTo(bench.host.environment, 'one'));
    expect(bench.state.thread.key.thread, 'one');
    expect(inside(find.byType(TabStrip), find.text('Fix login')), findsOne);

    await ask(tester, linkTo(bench.host.environment, 'gone'));
    expect(bench.state.notice.value!.text, contains('not on its agent host'));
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

  testWidgets('a key pressed while the thread is looked for turns the link '
      'into an offer', (tester) async {
    final bench = await show(tester);
    bench.host.threadList = [
      ...bench.host.threadList,
      threadOf('new', title: 'Nightly'),
    ];
    final looked = bench.host.gates['threads'] = Completer<void>();
    askedLink.value = linkTo(bench.host.environment, 'new');
    await tester.pump();
    await key(tester, .keyA);
    looked.complete();
    await tester.pumpAndSettle();
    expect(bench.state.thread.key.thread, 'one');
    await tester.pump(noticeFade);
    await tester.pumpAndSettle();
    await tap(tester, find.byKey(const Key('status')));
    await tap(tester, find.textContaining('Nightly').last);
    await tap(tester, find.text('Open'));
    expect(bench.state.thread.key.thread, 'new');

    bench.host.threadList = [...bench.host.threadList, threadOf('next')];
    final again = bench.host.gates['threads'] = Completer<void>();
    askedLink.value = linkTo(bench.host.environment, 'next');
    await tester.pump(const Duration(seconds: 2));
    again.complete();
    await tester.pumpAndSettle();
    expect(bench.state.thread.key.thread, 'next');
  });

  testWidgets('Copy prompt link names the message', (tester) async {
    final bench = await show(tester, transcript: [prompt(1, 'Fix it')]);
    await bench.hover(find.text('Fix it'));
    expect(
      await copied(
        tester,
        () => tap(tester, find.byTooltip('Copy prompt link')),
      ),
      linkTo(bench.host.environment, 'one', 'prompt-1'),
    );
    await tester.pumpWidget(const SizedBox());
    askedLink.value = linkTo(bench.host.environment, 'two');
    await bench.show();
    await tester.pumpAndSettle();
    expect(bench.state.thread.key.thread, 'two');
  });

  testWidgets('the system hands over a link that came before', (tester) async {
    const channel = MethodChannel('liquid/links');
    final messenger = tester.binding.defaultBinaryMessenger;
    messenger.setMockMethodCallHandler(channel, (call) async => 'before');
    addTearDown(() => messenger.setMockMethodCallHandler(channel, null));
    await followIncomingLinks();
    expect(askedLink.value, 'before');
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
        copied(tester, () => bench.press(.keyC, shift: true));
    expect(await press(), pullRequestOf().url);
    expect(bench.state.notice.value!.text, 'PR link copied');
    await bench.press(.keyJ, shift: true);
    bench.session.browserTabUpdates.add([
      browserTabOf('opened', url: 'https://example.com/docs'),
    ]);
    await tester.pumpAndSettle();
    expect(await press(), 'https://example.com/docs');
    expect(bench.state.notice.value!.text, 'Browser URL copied');
  });
}
