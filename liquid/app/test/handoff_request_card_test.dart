import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/rust/api/events.dart';
import 'package:liquid/src/rust/api/timeline.dart';
import 'package:liquid/src/rust/third_party/meta_harness_core.dart';

import 'chat_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';

const _question = 'Move this thread to another agent host?';

BridgeItem _asked({
  ChatEventState state = .waiting,
  String source = 'pending',
  String? to,
  String? note,
  HandoffRequest? request,
}) => item(
  20,
  .event,
  event: BridgeChatEvent(
    kind: .handoffRequest,
    state: state,
    from: const [],
    to: to,
    note: note,
    source: source,
    request: request,
  ),
);

HandoffOption _option(
  String environment,
  String label, {
  List<HandoffProject> projects = const [],
}) => HandoffOption(
  environmentId: environment,
  label: label,
  projectSelectionRequired: projects.isNotEmpty,
  projectChoices: projects,
);

HandoffProject _project(String id) =>
    HandoffProject(id: id, title: id, workspaceRoot: '/work/$id');

void main() {
  setUp(readPlainMarkdown);

  Future<ChatBench> show(WidgetTester tester, BridgeItem asked) => showChat(
    tester,
    transcript: [userMessage(1, 'Go'), chatItem(asked, 1, '')],
    threads: [threadOf('thread-1', title: 'Fix login')],
    prepare: (host) => host.handoffOptionList = [
      _option('studio', 'Studio'),
      _option('desk', 'Desk', projects: [_project('docs'), _project('acme')]),
    ],
  );

  const suggested = HandoffRequest(
    id: 'ask-1',
    environment: 'desk',
    project: 'acme',
  );

  testWidgets('an agent only asks: the thread moves once a person has seen the '
      'suggestion and chosen Move', (tester) async {
    final chat = await show(
      tester,
      _asked(to: 'Desk', note: 'Run the tests', request: suggested),
    );
    expectOne(find.text(_question));
    expectOne(find.text('Desk, suggested by the agent'));
    expectOne(find.text('“Run the tests”'));
    expect(chat.host.calls.where((call) => call.contains('handoff')), [
      'handoff options thread-1',
    ]);

    await tap(tester, find.text('Move…'));
    expect(
      chat.host.calls.where((call) => call.contains('handoff start')),
      isEmpty,
    );
    await tap(tester, find.text('Move to Desk'));
    expect(chat.host.calls, contains('handoff start thread-1 desk acme ask-1'));

    await chat.emit(
      .itemUpdated,
      item: _asked(state: .completed, source: 'accepted', to: 'Desk'),
    );
    expectNone(find.text(_question));
    expectOne(
      find.text('Move this thread · Accepted for Desk', findRichText: true),
    );

    await chat.emit(
      .itemUpdated,
      item: _asked(
        state: .failed,
        source: 'accepted',
        to: 'Desk',
        note: 'Desk is offline',
      ),
    );
    expectOne(
      find.text(
        'Move this thread · Accepted for Desk  Desk is offline',
        findRichText: true,
      ),
    );
  });

  testWidgets('a suggested agent host that cannot take the thread leaves the '
      'choice open', (tester) async {
    await show(
      tester,
      _asked(
        request: const HandoffRequest(id: 'ask-1', environment: 'gone'),
      ),
    );
    expectOne(find.text('Choose'));
    await tap(tester, find.text('Move'));
    expectOne(find.text('Choose'));
  });

  testWidgets('Move waits once the hosts are known and once another is chosen, '
      'and the dialog keeps the chosen host', (tester) async {
    final hosts = Completer<void>();
    final chat = await showChat(
      tester,
      transcript: [
        for (var turn = 1; turn <= 40; turn++) userMessage(turn, 'Go $turn'),
        chatItem(
          _asked(
            to: 'Studio',
            request: const HandoffRequest(id: 'ask-1', environment: 'studio'),
          ),
          40,
          '',
        ),
      ],
      threads: [threadOf('thread-1', title: 'Fix login')],
      prepare: (host) => host
        ..gates['handoffOptions'] = hosts
        ..handoffOptionList = [
          _option('studio', 'Studio'),
          _option('attic', 'Attic'),
          _option('desk', 'Desk', projects: [_project('docs')]),
        ],
    );
    Iterable<String> started() =>
        chat.host.calls.where((call) => call.contains('handoff start'));
    Future<void> clickAtOnce() async {
      await tester.tap(find.text('Move'), warnIfMissed: false);
      await tester.pumpAndSettle();
      expect(started(), isEmpty);
    }

    await tester.pump(answerStands);
    hosts.complete();
    await tester.pumpAndSettle(const Duration(milliseconds: 1));
    await clickAtOnce();
    await tester.pump(answerStands);
    await tap(tester, find.text('Studio, suggested by the agent'));
    await tap(tester, find.text('Attic'));
    await clickAtOnce();

    await tap(tester, find.text('Attic'));
    await tap(tester, find.text('Desk'));
    await tap(tester, find.text('Move…'));
    expectOne(find.text('Move to Desk'));
  });

  testWidgets('Not now declines the request and moves nothing', (tester) async {
    final chat = await show(tester, _asked(request: suggested));
    await tap(tester, find.text('Not now'));
    expect(chat.host.calls.where((call) => call.contains('handoff')), [
      'handoff options thread-1',
      'handoff decline thread-1 ask-1',
    ]);
  });
}
