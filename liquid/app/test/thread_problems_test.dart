import 'dart:async';

import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/host_notices.dart';
import 'package:liquid/src/rust/api/timeline.dart';
import 'package:liquid/src/rust/third_party/meta_harness_core.dart';
import 'package:liquid/src/session/session_state.dart';

import 'chat_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';

ProviderStatus _status(ProviderProblem? problem) => ProviderStatus(
  removable: false,
  instance: choiceOf('claude-opus-5-5').instance,
  driver: 'claudeAgent',
  name: 'Claude',
  enabled: true,
  status: problem == null ? .ready : .error,
  headline: '',
  problem: problem,
);

const _signedOut = ProviderProblem(
  title: 'Claude is unauthenticated',
  message: 'Sign in via the CLI to authenticate again.',
  warning: false,
);

BridgeThreadActivity _failed(String source) => BridgeThreadActivity(
  background: const [],
  failure: ThreadFailure(message: 'The model is overloaded.', source: source),
);

void main() {
  setUp(readPlainMarkdown);

  final signedOut = find.text('Claude is unauthenticated');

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
    expectOne(mentioning(['Sign in', 'CLI']));

    chat.host.failures['providerStatuses'] = 'offline';
    await tap(tester, find.text('Refresh'));
    expectOne(signedOut);
    expectOne(find.textContaining('out of date'));
    expect(chat.host.refreshedProviders, [_status(null).instance]);
    final gate = chat.host.gates['refreshProvider'] = Completer<void>();
    await tapAndPump(tester, find.text('Refresh'));
    expectOne(find.text('Refreshing...'));
    chat.host.providerStatusList = [_status(null)];
    await letArrive(tester, gate);
    expectNone(signedOut);
    expect(
      chat.host.refreshedProviders,
      List.filled(2, _status(null).instance),
    );

    await chat.setActivity(_failed('run-1'));
    await tap(tester, find.byTooltip('Dismiss error'));
    await chat.setActivity(_failed('run-2'));
    expectOne(find.text('The model is overloaded.'));
    chat.host.providerStatusList = [_status(_signedOut)];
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
    expectOne(signedOut);
    chat.state.failHost(null, 'offline');
    await tester.pumpAndSettle();
    expectOne(signedOut);
  });
}
