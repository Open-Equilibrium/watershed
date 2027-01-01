import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/config_proposals.dart';
import 'package:liquid/src/session/session_state.dart';

import 'capabilities_kit.dart';
import 'fake_backend.dart';

class _Host() extends FakeAgentHost {
  List<BridgeConfigProposal> pending = [];

  @override
  Future<List<BridgeConfigProposal>> configurationProposals() async => pending;
}

void main() {
  testWidgets('reopening Capabilities shows newly pending Skills', (
    tester,
  ) async {
    final host = _Host();
    final session = SessionState(host);
    addTearDown(session.dispose);
    await CapsKit().show(tester, session: session);
    await tester.tap(find.text('Pending proposals'));
    await tester.pumpAndSettle();
    expect(find.textContaining('No pending Skill proposals'), findsOneWidget);
    await tester.tap(find.text('Messages').first);
    await tester.pumpAndSettle();
    host.pending = const [
      BridgeConfigProposal(
        number: 8,
        revision: 1,
        digest: 'new',
        otherChanges: false,
        skills: [
          BridgeProposedSkill(name: 'guide', after: {'SKILL.md': '# Guide'}),
        ],
      ),
    ];
    await tester.tap(find.byTooltip('Capabilities'));
    await tester.pumpAndSettle();
    expect(find.text('Add the Skill “guide”'), findsOneWidget);
  });
}
