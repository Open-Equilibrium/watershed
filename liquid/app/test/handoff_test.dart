import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/handoff_dialog.dart';
import 'package:liquid/src/agent/handoff_notice.dart';
import 'package:liquid/src/rust/api/handoff.dart';
import 'package:liquid/src/session/handoff_model.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/theme/theme.dart';

import 'fake_backend.dart';

BridgeHandoffOption option(
  String environment,
  String label, {
  String? reason,
  bool needsProject = false,
  List<BridgeProjectChoice> choices = const [],
}) => BridgeHandoffOption(
  environmentId: environment,
  label: label,
  projectId: null,
  reason: reason,
  projectSelectionRequired: needsProject,
  projectChoices: choices,
);

void main() {
  test(
    'a move starts on the chosen agent host, with the project T3 asks for',
    () async {
      final source = FakeAgentHost()
        ..handoffOptionList = [
          option('env-studio', 'Studio'),
          option(
            'env-laptop',
            'Laptop',
            reason: 'Several projects there have this repository; pick one.',
            needsProject: true,
            choices: const [
              BridgeProjectChoice(
                id: 'project-acme',
                title: 'Acme',
                workspaceRoot: '/work/acme',
              ),
            ],
          ),
        ];
      final model = HandoffModel(
        source: source,
        root: acmeRoot,
        threadId: 'thread-1',
        sourceName: 'Mac',
        targetHost: (_) async => FakeAgentHost(),
      );

      await model.load();
      expect(model.selected?.label, 'Studio', reason: 'T3 chooses the first');
      await model.select(model.options[1]);
      expect(model.canMove, isFalse, reason: 'a project is still missing');

      model.pickProject(model.options[1].projectChoices.single);
      expect(model.canMove, isTrue);
      await model.start();
      expect(
        source.calls,
        contains('handoff start thread-1 env-laptop project-acme'),
      );
      expect(source.session.handoff?.state, BridgeHandoffState.departing);
    },
  );

  testWidgets(
    'the dialog shows T3 reasons and waits for the project before moving',
    (tester) async {
      final source = FakeAgentHost()
        ..handoffOptionList = [
          option('env-studio', 'Studio'),
          option(
            'env-laptop',
            'Laptop',
            reason: 'Several projects there have this repository; pick one.',
            needsProject: true,
            choices: const [
              BridgeProjectChoice(
                id: 'project-acme',
                title: 'Acme',
                workspaceRoot: '/work/acme',
              ),
            ],
          ),
        ];
      final model = HandoffModel(
        source: source,
        root: acmeRoot,
        threadId: 'thread-1',
        sourceName: 'Mac',
        targetHost: (_) async => FakeAgentHost(),
      );
      await model.load();
      var started = '';
      await tester.pumpWidget(
        MaterialApp(
          theme: liquidTheme(Brightness.light),
          home: Scaffold(
            body: HandoffDialog(
              model: model,
              onStarted: (label) => started = label,
              onFailed: (label, message) => started = '$label: $message',
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      expect(find.text('Continue on another agent host'), findsOneWidget);
      expect(find.text('Move to Studio'), findsOneWidget);

      await tester.tap(find.text('Laptop'));
      await tester.pumpAndSettle();
      expect(find.text('Move to Laptop'), findsOneWidget);
      expect(
        find.text('Several projects there have this repository; pick one.'),
        findsOneWidget,
      );
      await tester.tap(find.text('Move to Laptop'));
      await tester.pumpAndSettle();
      expect(
        source.calls,
        isNot(contains('handoff start thread-1 env-laptop null')),
      );

      await tester.tap(find.text('Acme · /work/acme'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Move to Laptop'));
      await tester.pumpAndSettle();
      expect(started, 'Laptop');
      expect(
        source.calls,
        contains('handoff start thread-1 env-laptop project-acme'),
      );
    },
  );

  testWidgets(
    'the notice of a departed move says the copy is read-only and opens it',
    (tester) async {
      final state = SessionState(FakeAgentHost());
      addTearDown(state.dispose);
      await tester.pumpWidget(
        MaterialApp(
          theme: liquidTheme(Brightness.light),
          home: Scaffold(
            body: HandoffNotice(
              state: state,
              handoff: const BridgeHandoff(
                state: BridgeHandoffState.departed,
                handoffId: 'handoff-1',
                environmentId: 'env-studio',
                label: 'Studio',
                projectId: null,
                acceptedAt: null,
                threadId: 'thread-9',
                lastError: null,
              ),
              onRetry: () {},
            ),
          ),
        ),
      );
      expect(find.text('This thread continues on Studio'), findsOneWidget);
      expect(find.text('This copy is read-only.'), findsOneWidget);
      expect(find.text('Open on Studio'), findsOneWidget);
    },
  );
}
