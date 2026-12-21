import 'dart:async';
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

const _database = [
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
];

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

Future<SessionState> _show(
  WidgetTester tester,
  BridgeRequest request, [
  FakeSession? session,
]) async {
  session ??= FakeSession();
  session.current = snapshotOf(requests: [request]);
  final state = SessionState(FakeAgentHost(session: session));
  addTearDown(state.dispose);
  await tester.pump();
  await state.openThread('thread-1', root: acmeRoot);
  await pumpApp(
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
  return state;
}

EditableText _field(WidgetTester tester) =>
    tester.widget(find.byType(EditableText).last);

Iterable<String> _answers(FakeSession session) =>
    session.calls.where((call) => call.startsWith('answerSecret'));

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

  testWidgets('shows the reason and where the value is kept, and keeps the '
      'typed value out of sight and out of the semantics until Show', (
    tester,
  ) async {
    await _show(tester, _request('s1'));
    expectOne(find.text('Stored securely, never shown to the agent'));
    expectOne(find.textContaining('I need a token'));
    expectOne(find.text('Paste the secret'));
    final show = find.bySemanticsLabel('Show GITHUB_TOKEN');

    await _type(tester, find.byType(TextField), 'ghp_secret');
    expect(_field(tester).obscureText, isTrue);
    expect(
      _semanticsText(tester.getSemantics(find.byType(SecretCard))),
      isNot(contains('ghp_secret')),
    );
    await tap(tester, show);
    expect(_field(tester).obscureText, isFalse);
    expect(
      tester.getSemantics(show).flagsCollection.isToggled,
      ui.Tristate.isTrue,
    );
  });

  testWidgets('a failed answer shows the alert, keeps the value for a retry of '
      'the same request, and repeats neither value nor error elsewhere', (
    tester,
  ) async {
    final session = FakeSession();
    final state = await _show(tester, _request('s1'), session);
    await _type(tester, find.byType(TextField), 'ghp_secret');
    final typed = _field(tester).controller;
    for (final button in ['Save securely', 'Decline']) {
      for (final call in ['answerSecret s1', 'declineSecret s1']) {
        session.failures[call] = StateError('refused ghp_secret');
      }
      await tap(tester, find.text(button));
      expectOne(find.text('Could not answer the request. Try again.'));
      expect(typed.text, 'ghp_secret');
      expect(state.notices.value, isEmpty);
      final read = _semanticsText(tester.getSemantics(find.byType(SecretCard)));
      expect(read, isNot(contains('ghp_secret')));
      expect(read, isNot(contains('refused')));
    }
    session.failures.clear();
    await tap(tester, find.text('Save securely'));
    expect(_answers(session), [
      for (var sent = 0; sent < 2; sent++)
        'answerSecret s1 GITHUB_TOKEN=ghp_secret',
    ]);
    expect(typed.text, isEmpty);
  });

  testWidgets('the typed value is erased when the request is saved, declined, '
      'ends, or leaves the screen', (tester) async {
    for (final end in <Future<void> Function(FakeSession)>[
      (_) => tap(tester, find.text('Save securely')),
      (_) => tap(tester, find.text('Decline')),
      (session) async => session.emit(
        event(BridgeEventKind.requestResolved, 2, requestId: 's1'),
      ),
      (_) => tester.pumpWidget(const SizedBox()),
    ]) {
      final session = FakeSession();
      await tester.pumpWidget(const SizedBox());
      await _show(tester, _request('s1'), session);
      await _type(tester, find.byType(TextField), 'ghp_secret');
      final typed = _field(tester).controller;
      await end(session);
      await tester.pumpAndSettle();
      expect(typed.text, isEmpty);
    }
  });

  testWidgets('a request that ends during a save which then fails erases the '
      'value at once and offers no retry', (tester) async {
    final session = FakeSession();
    final saving = session.gates['answerSecret s1'] = Completer<void>();
    session.failures['answerSecret s1'] = StateError('host unreachable');
    await _show(tester, _request('s1'), session);
    await _type(tester, find.byType(TextField), 'ghp_secret');
    final typed = _field(tester).controller;
    await tester.tap(find.text('Save securely'));
    await tester.pump();
    session.emit(event(BridgeEventKind.requestResolved, 2, requestId: 's1'));
    await tester.pump();
    expect(typed.text, isEmpty);
    await tester.enterText(find.byType(TextField), 'ghp_again');
    saving.complete();
    await tester.pumpAndSettle();
    expect(typed.text, isEmpty);
    expectOne(find.text('GITHUB_TOKEN · Request ended'));
  });

  for (final (url, opens) in [
    ('https://github.com/settings/tokens', true),
    ('http://example.com/token', false),
  ]) {
    testWidgets('a link to $url ${opens ? 'opens' : 'is not tappable'}', (
      tester,
    ) async {
      await _show(tester, _request('s1', url: url));
      await tap(tester, find.text(Uri.parse(url).host));

      expect(opened, opens ? equals([url]) : isEmpty);
    });
  }

  testWidgets(
    'file delivery stacks its fields, hides only the secret ones, focuses the '
    'first empty one on a click and saves them all',
    (tester) async {
      final session = FakeSession();
      await _show(
        tester,
        _request(
          's2',
          label: 'Staging database',
          file: true,
          fields: _database,
        ),
        session,
      );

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
      expect(_answers(session), isEmpty);
      await tap(tester, find.text('Staging database'));
      expect(_field(tester).focusNode.hasPrimaryFocus, isTrue);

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
        await _show(
          tester,
          _request(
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
          ),
          session,
        );

        expect(find.text('Code (optional)'), findsOneWidget);
        expect(find.text('User'), required ? findsOneWidget : findsNothing);
        await _type(tester, find.byType(EditableText).first, typed);
        await tap(tester, find.text('Save securely'));

        expect(
          _answers(session),
          saved == null ? isEmpty : ['answerSecret s2 $saved'],
        );
      },
    );
  }

  testWidgets('a request that ends unanswered reads Request ended', (
    tester,
  ) async {
    final session = FakeSession();
    await _show(tester, _request('s1'), session);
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
