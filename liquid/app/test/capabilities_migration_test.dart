import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/capabilities.dart';
import 'package:liquid/src/rust/api/thread_tools.dart';

import 'capabilities_connected_kit.dart';
import 'capabilities_kit.dart';

void main() {
  testWidgets(
    'a formerly limited server stays off when its notice is dismissed',
    (tester) async {
      final kit = ConnectedKit();
      await kit.show(tester);
      final core = kit.core;
      core.seedSets();
      const name = 'Hiring';
      final entry = core.idOf('github.json');
      final original = core.setNamed(name);
      core.now((bridge) => bridge.capabilitiesDeleteSet(setId: original.id));
      const set = BridgeHostSet(
        id: '11111111111111111111111111111111',
        name: name,
        skills: ['budget-check'],
        servers: [],
        switchedOff: ['github'],
      );
      const sets = BridgeHostSets(
        sets: [set],
        skills: [],
        servers: [],
        liquidSkills: [],
      );
      const desired = BridgeCapabilities(
        instructions: [],
        skills: [],
        mcpServers: [],
        sets: sets,
      );
      core.now(
        (bridge) =>
            bridge.capabilitiesAddSets(host: 'Laptop', desired: desired),
      );
      await settle(tester);
      await tester.tap(inSidebar(name));
      await settle(tester);
      final notice = find.textContaining('github was switched off');
      expect(notice, findsOneWidget);
      expect(core.setNamed(name).serverIds, isEmpty);
      await tester.tap(find.text('Dismiss'));
      await settle(tester);
      expect(notice, findsNothing);
      expect(core.setNamed(name).serverIds, isEmpty);
      await tester.tap(find.bySemanticsLabel('github in Hiring'));
      await settle(tester);
      expect(core.setNamed(name).serverIds, [entry]);
    },
  );
}
