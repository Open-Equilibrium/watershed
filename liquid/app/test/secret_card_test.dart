import 'dart:io';
import 'dart:ui' as ui;

import 'package:flutter/material.dart';
import 'package:flutter/semantics.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/secret_card.dart';
import 'package:liquid/src/agent/session_menus.dart' show runOpener;
import 'package:liquid/src/rust/api/events.dart';
import 'package:liquid/src/rust/api/thread.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/workspace/markdown_view.dart';

import 'fake_backend.dart';
import 'focus_kit.dart';
import 'page_kit.dart';

const _delivered =
    'Kept out of chat, in private files this agent’s commands can read for 24 hours';

BridgeRequest _request(
  String id, {
  String label = 'GITHUB_TOKEN',
  bool file = false,
  String? url,
  List<BridgeSecretField> fields = const [
    BridgeSecretField(
      name: 'GITHUB_TOKEN',
      label: 'GITHUB_TOKEN',
      secret: true,
      optional: false,
    ),
  ],
}) => BridgeRequest(
  id: id,
  turn: 1,
  questions: const [],
  secret: BridgeSecretRequest(
    label: label,
    reason: 'I need a token with repo scope to push the branch.',
    url: url,
    file: file,
    fields: fields,
  ),
);

Future<SessionState> _open(
  WidgetTester tester,
  FakeSession session,
  List<BridgeRequest> requests,
) async {
  session.current = snapshotOf(requests: requests);
  final state = SessionState(FakeAgentHost(session: session));
  addTearDown(state.dispose);
  await tester.pump();
  await state.openThread('thread-1', root: acmeRoot);
  await tester.pump();
  return state;
}

Future<void> _card(
  WidgetTester tester,
  SessionState state,
  BridgeRequest request,
) => pumpApp(
  tester,
  Material(
    child: Align(
      child: SizedBox(
        width: 640,
        child: SecretCard(state: state, request: request),
      ),
    ),
  ),
);

Future<void> _type(WidgetTester tester, Finder field, String text) async {
  await tester.enterText(field, text);
  await tester.pump();
}

String _semanticsText(SemanticsNode node) {
  final text = StringBuffer()
    ..write(node.label)
    ..write(node.value)
    ..write(node.hint)
    ..write(node.tooltip);
  node.visitChildren((child) {
    text.write(_semanticsText(child));
    return true;
  });
  return text.toString();
}

void main() {
  final opened = <String>[];

  setUp(() {
    opened.clear();
    final original = runOpener;
    runOpener = (program, arguments) async {
      opened.add(arguments.last);
      return ProcessResult(0, 0, '', '');
    };
    addTearDown(() => runOpener = original);
    ChatMarkdown.read = (text) => plainMarkdown(text, true);
  });

  testWidgets('shows the label, the reason and where the value is kept', (
    tester,
  ) async {
    final request = _request('s1');
    final state = await _open(tester, FakeSession(), [request]);
    await _card(tester, state, request);

    expect(
      find.text('Stored securely, never shown to the agent'),
      findsOneWidget,
    );
    expect(find.textContaining('I need a token'), findsOneWidget);
    expect(find.text('Paste the secret'), findsOneWidget);
    expect(find.bySemanticsLabel('Show GITHUB_TOKEN'), findsOneWidget);
  });

  testWidgets(
    'a failed answer shows the alert and keeps the value in the field',
    (tester) async {
      final session = FakeSession()
        ..failures['answerSecret s1'] = StateError('host unreachable');
      final request = _request('s1');
      final state = await _open(tester, session, [request]);
      await _card(tester, state, request);

      await _type(tester, find.byType(TextField), 'ghp_secret');
      await tap(tester, find.text('Save securely'));

      expect(
        find.text('Could not answer the request. Try again.'),
        findsOneWidget,
      );
      expect(
        tester.widget<EditableText>(find.byType(EditableText)).controller.text,
        'ghp_secret',
      );
    },
  );

  testWidgets('Show reveals the value and reports its pressed state', (
    tester,
  ) async {
    final request = _request('s1');
    final state = await _open(tester, FakeSession(), [request]);
    await _card(tester, state, request);
    final show = find.bySemanticsLabel('Show GITHUB_TOKEN');

    expect(
      tester.widget<EditableText>(find.byType(EditableText)).obscureText,
      isTrue,
    );
    await tap(tester, show);

    expect(
      tester.widget<EditableText>(find.byType(EditableText)).obscureText,
      isFalse,
    );
    expect(
      tester.getSemantics(show).flagsCollection.isToggled,
      ui.Tristate.isTrue,
    );
  });

  testWidgets(
    'the typed value never appears in the semantics tree while hidden',
    (tester) async {
      final request = _request('s1');
      final state = await _open(tester, FakeSession(), [request]);
      await _card(tester, state, request);

      await _type(tester, find.byType(TextField), 'ghp_secret');
      await tester.pump();

      expect(
        _semanticsText(tester.getSemantics(find.byType(SecretCard))),
        isNot(contains('ghp_secret')),
      );
    },
  );

  for (final (url, opens) in [
    ('https://github.com/settings/tokens', true),
    ('http://example.com/token', false),
  ]) {
    testWidgets('a link to $url ${opens ? 'opens' : 'is not tappable'}', (
      tester,
    ) async {
      final request = _request('s1', url: url);
      final state = await _open(tester, FakeSession(), [request]);
      await _card(tester, state, request);

      await tap(tester, find.text(Uri.parse(url).host));

      expect(opened, opens ? equals([url]) : isEmpty);
    });
  }

  testWidgets(
    'file delivery stacks its fields, hides only the secret ones and saves them all',
    (tester) async {
      final session = FakeSession();
      final request = _request(
        's2',
        label: 'Staging database',
        file: true,
        fields: const [
          BridgeSecretField(
            name: 'DB_USER',
            label: 'User',
            secret: false,
            optional: false,
          ),
          BridgeSecretField(
            name: 'DB_PASSWORD',
            label: 'Password',
            secret: true,
            optional: false,
          ),
        ],
      );
      final state = await _open(tester, session, [request]);
      await _card(tester, state, request);

      expect(find.text(_delivered), findsOneWidget);
      expect(find.bySemanticsLabel('Show Password'), findsOneWidget);
      expect(find.bySemanticsLabel('Show User'), findsNothing);
      expect(
        tester.getSemantics(find.byType(EditableText).first),
        isSemantics(label: 'User', isTextField: true),
      );
      expect(
        tester.getSemantics(find.byType(EditableText).last),
        isSemantics(label: 'Password\nPaste the secret', isTextField: true),
      );

      await _type(tester, find.byType(EditableText).first, 'dbuser');
      await tap(tester, find.text('Save securely'));
      expect(
        session.calls.where((call) => call.startsWith('answerSecret')),
        isEmpty,
      );

      await _type(tester, find.byType(EditableText).last, 'hunter2');
      await tester.testTextInput.receiveAction(TextInputAction.done);
      await tester.pumpAndSettle();
      expect(
        session.calls,
        contains('answerSecret s2 DB_USER=dbuser DB_PASSWORD=hunter2'),
      );
      expect(
        find.text('Staging database · Saved securely and kept private'),
        findsOneWidget,
      );
      expect(find.byType(TextField), findsNothing);
    },
  );

  for (final (required, typed, saved) in [
    (true, 'dbuser', 'DB_USER=dbuser DB_CODE='),
    (false, '', null),
  ]) {
    testWidgets(
      'an optional field may stay empty ${required ? 'beside a required value' : 'but not alone'}',
      (tester) async {
        final session = FakeSession();
        final request = _request(
          's2',
          label: 'Staging database',
          fields: [
            BridgeSecretField(
              name: 'DB_USER',
              label: 'User',
              secret: false,
              optional: !required,
            ),
            const BridgeSecretField(
              name: 'DB_CODE',
              label: 'Code',
              secret: true,
              optional: true,
            ),
          ],
        );
        final state = await _open(tester, session, [request]);
        await _card(tester, state, request);

        expect(find.text('Code (optional)'), findsOneWidget);
        expect(find.text('User'), required ? findsOneWidget : findsNothing);
        await _type(tester, find.byType(EditableText).first, typed);
        await tap(tester, find.text('Save securely'));

        expect(
          session.calls.where((call) => call.startsWith('answerSecret')),
          saved == null ? isEmpty : ['answerSecret s2 $saved'],
        );
      },
    );
  }

  testWidgets('a click on the card focuses its first empty field', (
    tester,
  ) async {
    final request = _request(
      's2',
      label: 'Staging database',
      file: true,
      fields: const [
        BridgeSecretField(
          name: 'DB_USER',
          label: 'User',
          secret: false,
          optional: false,
        ),
        BridgeSecretField(
          name: 'DB_PASSWORD',
          label: 'Password',
          secret: true,
          optional: false,
        ),
      ],
    );
    final state = await _open(tester, FakeSession(), [request]);
    await _card(tester, state, request);

    await _type(tester, find.byType(EditableText).first, 'dbuser');
    await tap(tester, find.text('Staging database'));

    expect(
      tester
          .widget<EditableText>(find.byType(EditableText).last)
          .focusNode
          .hasPrimaryFocus,
      isTrue,
    );
  });

  testWidgets('a request that ends unanswered reads Request ended', (
    tester,
  ) async {
    final session = FakeSession();
    final request = _request('s1');
    final state = await _open(tester, session, [request]);
    await _card(tester, state, request);

    session.emit(event(BridgeEventKind.requestResolved, 2, requestId: 's1'));
    await tester.pump();
    await tester.pumpAndSettle();

    expect(find.text('GITHUB_TOKEN · Request ended'), findsOneWidget);
  });

  testWidgets(
    'the Chat shows the card while the turn waits and keeps the answered line',
    (tester) async {
      final session = FakeSession();
      session.current = snapshotOf(
        transcript: [
          userMessage(1, 'Push the branch'),
          reply(1, 'Pushing needs a token.'),
        ],
        requests: [_request('s1')],
      );
      session.turnList = [turnOf(1, status: BridgeTurnStatus.running)];
      final state = SessionState(FakeAgentHost(session: session));
      addTearDown(state.dispose);
      await tester.pump();
      await state.openThread('thread-1', root: acmeRoot);
      await PageKit().show(tester, [], session: state);

      expect(find.text('Save securely'), findsOneWidget);
      expect(find.text('Waiting for input'), findsOneWidget);
      await tap(tester, find.text('Decline'));
      session.emit(event(BridgeEventKind.requestResolved, 2, requestId: 's1'));
      await tester.pump();
      await tester.pumpAndSettle();

      expect(find.text('GITHUB_TOKEN · Declined'), findsOneWidget);
      expect(find.text('Save securely'), findsNothing);
      expect(find.text('Waiting for input'), findsNothing);
    },
  );
}
