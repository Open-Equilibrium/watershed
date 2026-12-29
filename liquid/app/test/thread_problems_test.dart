import 'dart:async';

import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/host_notices.dart';
import 'package:liquid/src/rust/api/session.dart';
import 'package:liquid/src/rust/api/timeline.dart';
import 'package:liquid/src/rust/third_party/meta_harness_core.dart';
import 'package:liquid/src/session/session_state.dart';

import 'chat_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';

BridgeProviderStatus _status(BridgeProviderProblem? problem) =>
    BridgeProviderStatus(
      instance: choiceOf('claude-opus-5-5').instance,
      driver: 'claudeAgent',
      name: 'Claude',
      enabled: true,
      status: problem == null ? .ready : .error,
      headline: '',
      problem: problem,
    );

const _signedOut = BridgeProviderProblem(
  title: 'Claude is unauthenticated',
  message: 'Sign in via the CLI to authenticate again.',
  warning: false,
);

BridgeThreadActivity _failed(String source, {String? detail}) =>
    BridgeThreadActivity(
      background: const [],
      failure: BridgeThreadFailure(
        message: 'The model is overloaded.',
        detail: detail,
        source: source,
      ),
    );

class _SilentHost() extends FakeAgentHost {
  @override
  Future<List<BridgeProviderStatus>> providerStatuses() async =>
      throw 'timed out';
}

void main() {
  setUp(readPlainMarkdown);

  final signedOut = find.text('Claude is unauthenticated');
  final failed = find.text('The model is overloaded.');

  Future<ChatBench> show(
    WidgetTester tester, {
    Size size = const Size(1600, 900),
  }) => showChat(
    tester,
    size: size,
    transcript: [userMessage(1, 'Go'), reply(1, 'Done.')],
    prepare: (host) => host.providerStatusList = [_status(_signedOut)],
  );

  testWidgets('a problem of the thread’s provider is shown until a refresh '
      'finds it gone', (tester) async {
    final chat = await show(tester);
    expectOne(signedOut);
    expectOne(find.text('Sign in via the CLI to authenticate again.'));

    final gate = chat.host.gates['refreshProvider'] = Completer<void>();
    await tester.tap(find.text('Refresh'));
    await tester.pump();
    expectOne(find.text('Refreshing...'));
    chat.host.providerStatusList = [_status(null)];
    gate.complete();
    await tester.pumpAndSettle();
    expectNone(signedOut);
    expect(chat.host.refreshedProviders, [_status(null).instance]);
  });

  testWidgets('a problem of the thread’s provider goes once an update on the '
      'host mended it', (tester) async {
    final chat = await show(tester);
    expectOne(signedOut);
    chat.host.providerStatusList = [_status(null)];
    chat.host.noticeNews.add(
      const BridgeHostNotices(
        updates: [
          ProviderUpdate(
            instance: 'claudeAgent',
            name: 'Claude',
            driver: 'claudeAgent',
            canUpdate: false,
            state: .succeeded,
          ),
        ],
      ),
    );
    await tester.pumpAndSettle();
    expectNone(signedOut);
  });

  testWidgets('a problem of the thread’s provider stays while its host does '
      'not answer', (tester) async {
    final chat = await show(tester);
    await chat.setTurns([runningTurn(1)]);
    chat.host.failures['providerStatuses'] = 'timed out';
    await chat.setTurns([turnOf(1)]);
    expect(chat.host.failures, isEmpty);
    expectOne(signedOut);

    chat.state.failHost(null, 'offline');
    await tester.pumpAndSettle();
    expectOne(signedOut);
    await chat.state.addHost(null, _SilentHost());
    await tester.pumpAndSettle();
    expectOne(signedOut);
    await chat.state.addHost(null, FakeAgentHost()..providerStatusList = []);
    await tester.pumpAndSettle();
    expectNone(signedOut);
  });

  testWidgets('a dismissed provider problem stays away in other threads until '
      'it changes', (tester) async {
    final chat = await show(tester);
    await tap(tester, find.byTooltip('Dismiss Claude provider error'));
    expectNone(signedOut);
    await chat.open(
      'thread-2',
      FakeSession(id: 'thread-2')..chosen = choiceOf('claude-opus-5-5'),
    );
    expectNone(signedOut);

    chat.host.providerStatusList = [
      _status(
        const BridgeProviderProblem(
          title: 'Claude provider status',
          message: 'Claude provider is unavailable.',
          warning: false,
        ),
      ),
    ];
    await chat.setTurns([runningTurn(1)]);
    await chat.setTurns([turnOf(1)]);
    expectOne(find.text('Claude provider is unavailable.'));
  });

  testWidgets('a failed run says why, in full on request, and each failure is '
      'dismissed on its own', (tester) async {
    final chat = await show(tester);
    await chat.setActivity(_failed('run-1', detail: '{"code":529}'));
    expectOne(failed);
    await tap(tester, find.text('Show full error'));
    expectOne(find.text('{"code":529}'));
    await tap(tester, find.byTooltip('Dismiss error'));
    expectNone(find.text('{"code":529}'));

    await chat.setActivity(_failed('run-1'));
    expectNone(failed);
    await chat.setActivity(_failed('run-2'));
    expectOne(failed);
    await chat.setActivity(const BridgeThreadActivity(background: []));
    expectNone(failed);
  });

  testWidgets('both notices fit a narrow thread', (tester) async {
    final chat = await show(tester, size: const Size(860, 700));
    await chat.setActivity(_failed('run-1'));
    expectOne(signedOut);
    expectOne(failed);
    expect(tester.takeException(), isNull);
  });
}
