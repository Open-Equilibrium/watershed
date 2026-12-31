import 'dart:async';
import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/chat_item.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/rust/api/session.dart';
import 'package:liquid/src/rust/third_party/meta_harness_core.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/system_open.dart';

import 'fake_backend.dart';
import 'focus_kit.dart';
import 'steps_kit.dart';

const _landed = 'http://localhost:9999/callback?code=c1&state=s1';
const _finish = 'Finish sign-in';

void main() {
  final opened = <String>[];
  late FakeSession session;
  late SessionState state;

  setUp(() {
    opened.clear();
    session = FakeSession();
    final original = runOpener;
    runOpener = (program, arguments) async {
      opened.add(arguments.last);
      return ProcessResult(0, 0, '', '');
    };
    addTearDown(() => runOpener = original);
  });

  Future<void> show(WidgetTester tester, {bool requested = true}) async {
    session.current = snapshotOf(
      transcript: [
        chatItem(
          item(
            11,
            .systemNotice,
            ended: true,
            warning: !requested,
            mcpSignIn: McpSignIn(
              server: 'linear',
              requested: requested,
              atMs: 1000,
            ),
          ),
          1,
          'Sign in to linear for the agent to use it.',
        ),
      ],
    );
    state = SessionState(FakeAgentHost(session: session));
    addTearDown(state.dispose);
    await tester.pump();
    await state.openThread('thread-1', root: acmeRoot);
    await pumpApp(
      tester,
      Material(
        child: Align(
          child: SizedBox(
            width: 640,
            child: ValueListenableBuilder(
              valueListenable: state.thread.items,
              builder: (context, items, _) => Column(
                children: [
                  for (final item in items) ItemTile(item: item, state: state),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }

  Future<void> begin(WidgetTester tester) async {
    await tap(tester, find.text('Sign in'));
  }

  Future<void> paste(WidgetTester tester, String address) async {
    await tester.enterText(find.byType(TextField), address);
    await tester.pump();
    await tester.tap(find.text(_finish));
  }

  testWidgets('a server the agent just added is signed in from its card, with '
      'the address passed once', (tester) async {
    await show(tester);
    expectText(
      'You finish it in your browser. The agent can then use the server '
      'with your account.',
    );
    expect(session.calls, isNot(contains('startMcpSignIn linear')));
    await begin(tester);
    await tester.tap(find.text('Open sign-in page'));
    await tester.pumpAndSettle();
    expect(opened, ['https://mcp.example/authorize?state=s1']);
    expectOne(find.text('Never paste a password or a key.'));

    session.mcpSignedInMs = 2000;
    await paste(tester, ' $_landed ');
    await tester.pumpAndSettle();
    expect(session.calls, contains('finishMcpSignIn linear started $_landed'));
    expect(find.byType(ActionDialog), findsNothing);
    expectTexts(['Signed in to linear'], none: ['Sign in']);
    expect(state.notice.value?.text, 'Signed in to linear');
  });

  testWidgets('a refused address stays out of sight and a new page can be '
      'asked for', (tester) async {
    await show(tester);
    await begin(tester);
    session.failures['finishMcpSignIn linear'] = 'the sign-in has expired';
    await paste(tester, _landed);
    await tester.pumpAndSettle();
    expectOne(find.text('the sign-in has expired'));
    expectNone(find.textContaining('code=c1'));
    expectNone(find.text('Open sign-in page'));

    await tap(tester, find.text('Try again'));
    await paste(tester, _landed);
    await tester.pumpAndSettle();
    expectOne(find.text('Signed in to linear'));
  });

  testWidgets('a sign-in that fails after its dialog closed says so', (
    tester,
  ) async {
    await show(tester);
    await begin(tester);
    final gate = session.gates['finishMcpSignIn linear'] = Completer<void>();
    session.failures['finishMcpSignIn linear'] = 'the sign-in has expired';
    await paste(tester, _landed);
    await tester.pump(const Duration(milliseconds: 300));
    await key(tester, .escape);
    await tester.pumpAndSettle();
    await letArrive(tester, gate);
    expect(state.notice.value?.text, contains('the sign-in has expired'));
  });

  testWidgets('a page the system cannot open says so in the dialog, without '
      'its address', (tester) async {
    await show(tester);
    await begin(tester);
    runOpener = (_, _) async => ProcessResult(0, 1, '', 'no browser');
    await tester.tap(find.text('Open sign-in page'));
    await tester.pumpAndSettle();
    expectOne(
      find.descendant(
        of: find.byType(ActionDialog),
        matching: find.textContaining('Could not open the sign-in page.'),
      ),
    );
    expectNone(find.textContaining('state=s1'));
    expect(state.notice.value, isNull);
  });

  testWidgets('a start without a page or an error can be tried again', (
    tester,
  ) async {
    await show(tester);
    session.mcpSignInPage = const BridgeMcpSignInPage(providerThread: 'now');
    await begin(tester);
    expectOne(find.text('Try again'));
  });

  testWidgets('a page that arrives after Cancel opens nothing', (tester) async {
    await show(tester);
    final gate = session.gates['startMcpSignIn linear'] = Completer<void>();
    await press(tester, find.text('Sign in'));
    await tester.pump(const Duration(milliseconds: 300));
    expectOne(find.text('Starting the sign-in…'));
    await key(tester, .escape);
    await tester.pumpAndSettle();
    await letArrive(tester, gate);
    expect(find.byType(ActionDialog), findsNothing);
    expect(opened, isEmpty);
    expectOne(find.text('Sign in'));
  });
}
