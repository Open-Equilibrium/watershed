import 'dart:async';
import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/chat_item.dart';
import 'package:liquid/src/agent/session_menus.dart' show runOpener;
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/rust/api/events.dart';
import 'package:liquid/src/rust/api/session.dart';
import 'package:liquid/src/session/session_state.dart';

import 'fake_backend.dart';
import 'focus_kit.dart';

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
            BridgeItemKind.systemNotice,
            ended: true,
            warning: !requested,
            mcpSignIn: BridgeMcpSignIn(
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
    await tester.tap(find.text('Sign in'));
    await tester.pumpAndSettle();
  }

  Future<void> paste(WidgetTester tester, String address) async {
    await tester.enterText(find.byType(TextField), address);
    await tester.pump();
    await tester.tap(find.text(_finish));
  }

  testWidgets('a server the agent just added is signed in from its card, with '
      'the address passed once', (tester) async {
    await show(tester);
    expectOne(
      find.text(
        'The agent needs this sign-in to use the server. You’ll finish it in '
        'your browser.',
      ),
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
    expectOne(find.text('Signed in to linear'));
    expectNone(find.text('Sign in'));
    expect(state.notice.value?.text, 'Signed in to linear');
  });

  testWidgets('a refused address stays out of sight and the page can be used '
      'again', (tester) async {
    await show(tester);
    await begin(tester);
    session.failures['finishMcpSignIn linear'] = 'the sign-in has expired';
    await paste(tester, _landed);
    await tester.pumpAndSettle();
    expectOne(find.text('the sign-in has expired'));
    expectNone(find.textContaining('code=c1'));
    expectOne(find.text('Open sign-in page'));

    await paste(tester, _landed);
    await tester.pumpAndSettle();
    expectOne(find.text('Signed in to linear'));
  });

  testWidgets('a sign-in that does not start can be tried again, and a server '
      'signed in meanwhile needs no page', (tester) async {
    await show(tester, requested: false);
    expectOne(find.text('Sign in to linear for the agent to use it.'));
    session.failures['startMcpSignIn linear'] = 'the server is unreachable';
    await begin(tester);
    expectOne(find.text('the server is unreachable'));
    expect(find.byType(TextField), findsNothing);

    session.mcpSignInPage = const BridgeMcpSignInPage(providerThread: 'now');
    await tester.tap(find.text('Try again'));
    await tester.pumpAndSettle();
    expectOne(find.text('T3 did not confirm the sign-in.'));
    expectNone(find.text('Signed in to linear'));

    session.mcpSignInPage = const BridgeMcpSignInPage(
      providerThread: 'now',
      signedInMs: 2000,
    );
    await tester.tap(find.text('Try again'));
    await tester.pumpAndSettle();
    expect(find.byType(ActionDialog), findsNothing);
    expectOne(find.text('Signed in to linear'));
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

  testWidgets('a page that arrives after Cancel opens nothing', (tester) async {
    await show(tester);
    final gate = session.gates['startMcpSignIn linear'] = Completer<void>();
    await tester.tap(find.text('Sign in'));
    await tester.pump(const Duration(milliseconds: 300));
    expectOne(find.text('Starting the sign-in…'));
    await key(tester, LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    gate.complete();
    await tester.pumpAndSettle();
    expect(find.byType(ActionDialog), findsNothing);
    expect(opened, isEmpty);
    expectOne(find.text('Sign in'));
  });
}
