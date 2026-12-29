import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/chat_view.dart';
import 'package:liquid/src/agent/linked_thread_pane.dart';
import 'package:liquid/src/rust/api/command_output.dart';
import 'package:liquid/src/rust/api/linked_thread.dart';
import 'package:liquid/src/rust/api/thread.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/settings_page.dart';
import 'package:liquid/src/workspace/document_find.dart';
import 'package:liquid/src/workspace/markdown_view.dart';

import 'chat_kit.dart';
import 'fake_backend.dart' hide agentOf;
import 'focus_kit.dart';
import 'subagents_panel_test.dart' show agentOf;
import 'thread_browser_test.dart' show linkTo;

final _pane = find.byType(LinkedThreadPane);

Finder _in(Finder finder) => inside(_pane, finder);

BridgeLinkedThreadFrame _view(
  List<BridgeTranscriptItem> transcript, {
  List<BridgeTurn>? turns,
  BridgeEarlierTurns earlier = .none,
  String? oldest,
  int sequence = 1,
}) => BridgeLinkedThreadFrame(
  view: BridgeLinkedThreadView(
    title: 'Build it',
    snapshot: snapshotOf(
      sequence: sequence,
      transcript: transcript,
      turns: turns ?? [turnOf(1, files: 2)],
    ),
    earlier: earlier,
    oldest: oldest,
  ),
);

BridgeLinkedThreadFrame _failure(
  BridgeLinkedThreadProblem problem, [
  String message = '',
]) => BridgeLinkedThreadFrame(
  failure: BridgeLinkedThreadFailure(problem: problem, message: message),
);

void main() {
  setUp(readPlainMarkdown);

  Future<ChatBench> open(WidgetTester tester) async {
    final chat = await showChat(
      tester,
      threads: [threadOf('thread-1', title: 'Fix login')],
      prepare: (host) => host.session.family = lineageOf(
        subagents: [agentOf('Far', elsewhere: ('studio', 'env-studio', 'far'))],
      ),
    );
    await chat.openPanel('Subagents');
    await tap(tester, find.text('Far'));
    return chat;
  }

  Future<void> tell(
    WidgetTester tester,
    ChatBench chat,
    BridgeLinkedThreadFrame frame,
  ) async {
    chat.session.linkedThreads['far']!.add(frame);
    await tester.pumpAndSettle();
  }

  testWidgets('a subagent Liquid has no connection to is read beside the Chat '
      'through its host, with nothing that would act on it', (tester) async {
    final chat = await open(tester);
    expect(chat.state.thread.key.thread, 'thread-1');
    expect(chat.session.calls, contains('linked env-studio far'));
    expectOne(_in(find.text('Reading from studio…')));

    await tell(
      tester,
      chat,
      _view([userMessage(1, 'Build the app'), reply(1, 'Built.')]),
    );
    expectOne(_in(find.text('Build the app')));
    expectOne(_in(find.text('Built.')));
    expectOne(chat.tab('Build it'));
    expectOne(_in(find.text('on studio')));
    expectOne(_in(find.text('Read-only')));
    expectOne(_in(find.textContaining('On studio via')));
    expectNone(_in(find.byKey(const Key('composer'))));
    for (final action in [
      'Edit from here',
      'Fork from this response',
      'Reply to this response',
      'Copy prompt link',
      'Stop subagent',
      'Open in main view',
    ]) {
      expectNone(_in(find.byTooltip(action)));
    }
    expectNone(_in(find.textContaining('changed files')));

    await tell(
      tester,
      chat,
      BridgeLinkedThreadFrame(
        turns: [
          turnOf(1),
          turnOf(2, status: .running),
        ],
      ),
    );
    expectOne(_in(find.textContaining('· Working')));
    await tell(
      tester,
      chat,
      BridgeLinkedThreadFrame(
        event: event(.itemStarted, 2, turn: 2, item: item(21, .error)),
      ),
    );
    await tell(
      tester,
      chat,
      BridgeLinkedThreadFrame(
        event: event(
          .itemCompleted,
          3,
          turn: 2,
          item: item(21, .error, ended: true),
          text: 'The disk is full.',
        ),
      ),
    );
    expectOne(_in(find.text('The disk is full.')));
  });

  testWidgets('a local address in the tab never opens on the host of the '
      'Chat beside it', (tester) async {
    ChatMarkdown.read = (text) => [linkTo('http://localhost:3000/', 'App')];
    final chat = await open(tester);
    await tell(tester, chat, _view([reply(1, 'Built.')]));
    await tester.tapOnText(find.textRange.ofSubstring('App'));
    await tester.pumpAndSettle();
    expect(
      chat.state.notices.value.last.text,
      startsWith('localhost:3000 runs on studio.'),
    );
    expect(chat.session.calls, isNot(contains(startsWith('browser open'))));
  });

  testWidgets('a host that stops answering is named while what was read '
      'stays, and one that never answered says why', (tester) async {
    var chat = await open(tester);
    await tell(tester, chat, _failure(.unreachable, 'It is asleep.'));
    expectOne(_in(find.textContaining('studio is not answering')));
    expectOne(_in(find.text('It is asleep.')));
    chat.session.calls.clear();
    await tap(tester, _in(find.text('Try again')));
    expect(chat.session.calls, ['linked stop far', 'linked env-studio far']);
    expectOne(_in(find.text('Reading from studio…')));

    await tell(tester, chat, _view([userMessage(1, 'Build the app')]));
    await tell(tester, chat, _failure(.unreachable, 'It is asleep.'));
    expectOne(_in(find.text('Build the app')));
    expectOne(_in(find.textContaining('Showing what was read before.')));
    await tell(tester, chat, const BridgeLinkedThreadFrame());
    expectNone(_in(find.textContaining('is not answering')));

    await tell(tester, chat, _failure(.expired));
    expectOne(_in(find.textContaining('to studio expired')));
    expectNone(_in(find.text('Try again')));

    await tell(tester, chat, _failure(.tooLarge));
    expectOne(_in(find.text('This thread is too large to read here')));
    expectOne(
      _in(find.text('Open it on studio. Showing what was read before.')),
    );

    chat = await open(tester);
    chat.session.linkedThreads['far']!.addError('It does not know this.');
    await tester.pumpAndSettle();
    expectOne(_in(find.textContaining('Could not read this thread through')));
  });

  testWidgets('earlier turns load on request, and a tab shown again reads as '
      'far back as before', (tester) async {
    final chat = await open(tester);
    await tell(
      tester,
      chat,
      _view(
        [userMessage(2, 'And test it')],
        turns: [turnOf(1), turnOf(2)],
        earlier: .more,
      ),
    );
    await tap(tester, _in(find.text('Load earlier turns')));
    expect(chat.session.calls, contains('linked earlier far'));
    expectOne(_in(find.text('Loading earlier turns…')));
    await tell(
      tester,
      chat,
      _view(
        [userMessage(1, 'Build the app'), userMessage(2, 'And test it')],
        turns: [turnOf(1), turnOf(2)],
        oldest: 'item-1',
      ),
    );
    expectOne(_in(find.text('Build the app')));
    expectNone(_in(find.text('Load earlier turns')));

    await tap(tester, _in(find.byTooltip('Back to subagents')));
    expect(chat.session.calls.last, 'linked stop far');
    await tap(tester, chat.tab('Build it'));
    expect(chat.session.calls.last, 'linked env-studio far item-1');
    expectOne(_in(find.text('Build the app')));
  });

  testWidgets('find in the tab reads the earlier turns too and says when they '
      'are not all here', (tester) async {
    final chat = await open(tester);
    int reads() =>
        chat.session.calls.where((call) => call == 'linked earlier far').length;
    String label() =>
        tester.widget<DocumentFind>(_in(find.byType(DocumentFind))).label;
    Future<void> tellTurns(int from, BridgeEarlierTurns earlier) async {
      await tell(
        tester,
        chat,
        _view(
          [
            for (var turn = from; turn <= 4; turn++)
              reply(turn, 'Built part $turn'),
          ],
          turns: [for (var turn = 1; turn <= 4; turn++) turnOf(turn)],
          earlier: earlier,
        ),
      );
      await tester.pump(const Duration(milliseconds: 400));
    }

    await tellTurns(4, .more);
    await tap(tester, _in(find.text('Built part 4', findRichText: true)));
    await chat.press(.keyF);
    await tester.enterText(
      _in(find.byKey(const Key('document find field'))),
      'built',
    );
    await tester.pumpAndSettle();
    expect((label(), reads()), ('1/1+', 1));
    await tellTurns(3, .more);
    expect((label(), reads()), ('2/2+', 2));
    await tellTurns(2, .full);
    expect((label(), reads()), ('3/3+', 2));
    await tellTurns(1, .none);
    expect((label(), reads()), ('4/4', 2));
  });

  testWidgets('what the tab has shown is confirmed one call at a time, and '
      'counted anew when it is read again', (tester) async {
    final chat = await open(tester);
    final confirmed = chat.session.linkedApplied;
    final first = chat.session.gates['linkedThreadApplied'] = Completer<void>();
    await tell(tester, chat, _view([userMessage(1, 'Build the app')]));
    await tell(tester, chat, const BridgeLinkedThreadFrame(title: 'Build'));
    await tell(tester, chat, _failure(.unreachable));
    expect(confirmed, isEmpty);
    first.complete();
    await tester.pumpAndSettle();
    expect(confirmed.values, [
      [1, 3],
    ]);
    await tap(tester, _in(find.text('Try again')));
    await tell(tester, chat, _view([userMessage(1, 'Build the app')]));
    expect(confirmed.values, [
      [1, 3],
      [1],
    ]);
  });

  testWidgets('a thread longer than its host keeps says where the rest is', (
    tester,
  ) async {
    final chat = await open(tester);
    await tell(
      tester,
      chat,
      _view(
        [userMessage(2, 'And test it')],
        turns: [turnOf(1), turnOf(2)],
        earlier: .full,
      ),
    );
    expectOne(
      _in(find.text('No more turns fit here. The earlier ones are on studio.')),
    );
    expectNone(_in(find.text('Load earlier turns')));
  });

  testWidgets('the output of a command is read when its row opens', (
    tester,
  ) async {
    final chat = await open(tester);
    chat.session.linkedOutputs[12] = const BridgeCommandOutput(
      text: '12 passed',
      styles: [],
      firstLine: 0,
      truncated: false,
      running: false,
    );
    await tell(
      tester,
      chat,
      _view(
        [userMessage(1, 'Test it'), command(12, 1, 'make test')],
        turns: [turnOf(1, status: .running)],
      ),
    );
    expectNone(find.textContaining('12 passed'));
    await tap(tester, _in(find.text('Running command')));
    await tap(tester, _in(find.textContaining('make test')).first);
    expectOne(_in(find.textContaining('12 passed')));
  });

  testWidgets('the tab offers the settings that connect Liquid to the host, '
      'and its own view once it is', (tester) async {
    final chat = await open(tester);
    await tell(tester, chat, _view([userMessage(1, 'Build the app')]));
    final studio = FakeAgentHost()
      ..environment = 'env-studio'
      ..threadList = [threadOf('far', title: 'Build it')];
    await chat.state.addHost('studio', studio);
    await chat.state.loadThreads();
    await tester.pumpAndSettle();
    expectNone(_in(find.text('Connect to interact')));
    await tap(tester, _in(find.byTooltip('Open in main view')));
    expect(chat.state.thread.key, (environment: 'env-studio', thread: 'far'));
    expectNone(_pane);
    expectOne(find.byType(ChatView));

    final again = await open(tester);
    await tap(tester, _in(find.text('Connect to interact')));
    expect(
      tester.widget<SettingsPage>(find.byType(SettingsPage)).section,
      SettingsSection.agentHosts,
    );
    expect(again.state.thread.key.thread, 'thread-1');
  });
}
