import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/events.dart';
import 'package:liquid/src/rust/api/handoff.dart';
import 'package:liquid/src/rust/api/timeline.dart';

import 'chat_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';

const _question = 'Move this thread to another agent host?';

BridgeItem _asked({
  BridgeChatEventState state = BridgeChatEventState.waiting,
  String source = 'pending',
  String? to,
  String? note,
  BridgeHandoffRequest? request,
}) => item(
  20,
  BridgeItemKind.event,
  event: BridgeChatEvent(
    kind: BridgeChatEventKind.handoffRequest,
    state: state,
    from: const [],
    to: to,
    note: note,
    source: source,
    request: request,
  ),
);

BridgeHandoffOption _option(
  String environment,
  String label, {
  List<BridgeProjectChoice> projects = const [],
}) => BridgeHandoffOption(
  environmentId: environment,
  label: label,
  projectSelectionRequired: projects.isNotEmpty,
  projectChoices: projects,
);

BridgeProjectChoice _project(String id) =>
    BridgeProjectChoice(id: id, title: id, workspaceRoot: '/work/$id');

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

  const suggested = BridgeHandoffRequest(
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
    expectOne(find.textContaining('The agent suggests Desk.'));
    expectOne(find.textContaining('continues with: Run the tests'));
    expect(chat.host.calls.where((call) => call.contains('handoff')), isEmpty);

    await tap(tester, find.text('Move…'));
    expect(
      chat.host.calls.where((call) => call.contains('handoff start')),
      isEmpty,
    );
    await tap(tester, find.text('Move to Desk'));
    expect(chat.host.calls, contains('handoff start thread-1 desk acme ask-1'));

    await chat.emit(
      BridgeEventKind.itemUpdated,
      item: _asked(
        state: BridgeChatEventState.completed,
        source: 'accepted',
        to: 'Desk',
      ),
    );
    expectNone(find.text(_question));
    expectOne(
      find.text('Move this thread · Accepted for Desk', findRichText: true),
    );
  });

  testWidgets('a suggested agent host that cannot take the thread leaves the '
      'choice open', (tester) async {
    await show(
      tester,
      _asked(
        request: const BridgeHandoffRequest(id: 'ask-1', environment: 'gone'),
      ),
    );
    await tap(tester, find.text('Move…'));
    expectOne(find.text('Move thread'));
    expectNone(find.text('Move to Studio'));
  });

  testWidgets('Not now declines the request and moves nothing', (tester) async {
    final chat = await show(tester, _asked(request: suggested));
    await tap(tester, find.text('Not now'));
    expect(chat.host.calls.where((call) => call.contains('handoff')), [
      'handoff decline thread-1 ask-1',
    ]);
  });

  testWidgets(
    'an answered request is one line, and a copy of the thread cannot '
    'answer',
    (tester) async {
      for (final (asked, line) in [
        (_asked(), 'Waiting in the original thread'),
        (
          _asked(state: BridgeChatEventState.stopped, source: 'declined'),
          'Declined',
        ),
        (
          _asked(state: BridgeChatEventState.stopped, source: 'cancelled'),
          'Closed',
        ),
        (
          _asked(
            state: BridgeChatEventState.failed,
            source: 'accepted',
            to: 'Desk',
            note: 'Desk is offline',
          ),
          'Accepted for Desk  Desk is offline',
        ),
      ]) {
        await show(tester, asked);
        expectOne(find.text('Move this thread · $line', findRichText: true));
        expectNone(find.text('Not now'));
      }
    },
  );
}
