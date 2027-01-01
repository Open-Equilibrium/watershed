import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/config_ask.dart';
import 'package:liquid/src/diff/file_comparison.dart';
import 'package:liquid/src/rust/api/config_proposals.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/theme/theme.dart';

import 'fake_backend.dart';

Future<void> show(
  WidgetTester tester,
  SessionState session,
  FakeAgentHost host,
  BridgeConfigProposal proposal,
) async {
  await tester.pumpWidget(
    MaterialApp(
      theme: liquidTheme(.light),
      home: Scaffold(
        body: SingleChildScrollView(
          child: ConfigAsk(session, host, 'Studio', proposal, refresh: () {}),
        ),
      ),
    ),
  );
  await tester.pump(const Duration(seconds: 1));
}

void main() {
  testWidgets(
    'a large Skill opens with bounded rows and access to the last file',
    (tester) async {
      final host = FakeAgentHost();
      final session = SessionState(host);
      addTearDown(session.dispose);
      final body = '${'a' * 63}\n' * 1000;
      final proposal = BridgeConfigProposal(
        number: 8,
        revision: 1,
        digest: 'large',
        otherChanges: false,
        skills: [
          BridgeProposedSkill(
            name: 'guide',
            after: {
              'SKILL.md': body,
              for (var i = 1; i < 127; i++) 'guide-$i.md': body,
              'last.md': 'Last chapter\n$body',
            },
          ),
        ],
      );
      await show(tester, session, host, proposal);
      final rows = find.text('a' * 63, findRichText: true);
      expect(rows.evaluate().length, lessThanOrEqualTo(200));
      expect(find.text('Last chapter', findRichText: true), findsNothing);
      final last = find.text('last.md');
      await tester.ensureVisible(last);
      await tester.pump();
      await tester.tap(last);
      await tester.pump();
      expect(find.text('Last chapter', findRichText: true), findsOneWidget);
    },
  );

  testWidgets(
    'a replacement compares with this host and decline never installs',
    (tester) async {
      final host = FakeAgentHost();
      final session = SessionState(host);
      addTearDown(session.dispose);
      final text = '${'x' * 1100}<!-- <U+200B> -->\n';
      final proposal = BridgeConfigProposal(
        number: 42,
        revision: 18,
        digest: 'reviewed',
        otherChanges: false,
        skills: [
          BridgeProposedSkill(
            name: 'guide',
            before: const {'SKILL.md': 'old\n', 'gone': 'remove'},
            after: {'SKILL.md': text},
          ),
        ],
      );
      await show(tester, session, host, proposal);
      expect(find.text('old', findRichText: true), findsOneWidget);
      expect(find.text('remove', findRichText: true), findsOneWidget);
      expect(find.text(text.trimRight(), findRichText: true), findsOneWidget);
      await tester.tap(find.text('Full text'));
      await tester.pump();
      expect(find.text('old', findRichText: true), findsNothing);
      expect(
        tester
            .widgetList<FileComparison>(find.byType(FileComparison))
            .first
            .after,
        text,
      );
      await tester.ensureVisible(find.text('Decline'));
      await tester.pump();
      await tester.pump(const Duration(seconds: 1));
      await tester.tap(find.text('Decline'));
      await tester.pumpAndSettle();
      expect(host.configurationDecisions, [(proposal, false)]);
    },
  );

  testWidgets('a new script needs a second decision on the named host', (
    tester,
  ) async {
    final local = FakeAgentHost();
    final session = SessionState(local);
    addTearDown(session.dispose);
    final target = FakeAgentHost();
    const proposal = BridgeConfigProposal(
      number: 7,
      revision: 3,
      digest: 'first',
      otherChanges: false,
      skills: [
        BridgeProposedSkill(
          name: 'guide',
          after: {'SKILL.md': '# Guide', 'scripts/task.sh': 'echo hello'},
        ),
      ],
    );
    await show(tester, session, target, proposal);
    expect(
      tester
          .widgetList<FileComparison>(find.byType(FileComparison))
          .every((file) => file.fullText == true),
      isTrue,
    );
    await tester.ensureVisible(find.text('Allow…'));
    await tester.pump();
    await tester.pump(const Duration(seconds: 1));
    await tester.tap(find.text('Allow…'));
    await tester.pumpAndSettle();
    expect(target.configurationDecisions, isEmpty);
    await tester.pump(const Duration(seconds: 1));
    await tester.tap(find.text('Allow'));
    await tester.pumpAndSettle();
    expect(target.configurationDecisions, [(proposal, true)]);
    expect(local.configurationDecisions, isEmpty);
  });
}
