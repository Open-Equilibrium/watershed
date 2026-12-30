import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent_hosts/agent_hosts.dart';
import 'package:liquid/src/capabilities/foot.dart';
import 'package:liquid/src/capabilities/host_part.dart';
import 'package:liquid/src/capabilities/sync.dart';
import 'package:liquid/src/rust/api/thread_tools.dart';
import 'package:liquid/src/theme/theme.dart';

import 'capabilities_host_fake.dart';
import 'focus_kit.dart';

void main() {
  late FakeHostLinks links;
  late FakeArea model;
  late int opened;
  late int reviewed;
  CapabilitiesSync? sync;

  setUp(() {
    links = FakeHostLinks();
    model = FakeArea({codeReview: 'Review', github: '{\n  "command": "gh"\n}'});
    opened = 0;
    reviewed = 0;
    links
      ..hosts[null] = FakeHost()
      ..hosts[laptop] = FakeHost()
      ..hosts[build] = FakeHost()
      ..following[null] = studio
      ..following[laptop] = studio
      ..following[build] = studio
      ..up.addAll([null, laptop, build]);
  });

  tearDown(() {
    sync?.dispose();
    sync = null;
  });

  Future<CapabilitiesSync> show(
    WidgetTester tester, {
    List<SavedAgentHost> saved = const [],
    String item = 'id-Code review',
  }) async {
    final made = sync = CapabilitiesSync(
      hosts: agentHosts(links, hosts: saved),
      model: model,
      folder: folder,
      failed: (error) => throw error,
      clock: () => DateTime(2026, 12, 19, 9, 10),
    );
    await pumpApp(
      tester,
      Material(
        child: Column(
          crossAxisAlignment: .start,
          children: [
            Row(
              children: [
                const Text('Instruction'),
                HostPart(
                  sync: made,
                  itemId: item,
                  review: () => reviewed++,
                  openAgentHosts: () => opened++,
                ),
              ],
            ),
            const Spacer(),
            SizedBox(
              width: 260,
              child: CapabilitiesFoot(
                sync: made,
                openAgentHosts: () => opened++,
              ),
            ),
          ],
        ),
      ),
      size: const Size(1000, 800),
    );
    await made.start();
    await tester.pumpAndSettle();
    return made;
  }

  testWidgets('a host whose sets would be lost waits for the person, and the '
      'foot leads to where it asks', (tester) async {
    links.hosts[laptop]!.sets = const BridgeHostSets(
      sets: [BridgeHostSet(id: 's1', name: 'Hiring', skills: [], servers: [])],
      skills: [],
      servers: [],
      liquidSkills: [],
    );
    final s = await show(tester, saved: [saved('Laptop', laptop)]);

    expectOne(find.text('Waiting for Laptop'));
    expect(
      waitingTip(s.resultOf(codeReview).waiting),
      'Laptop has capability sets this Workspace does not have. It gets this '
      'Workspace once you add them or apply without them in Settings › Agent '
      'hosts.',
    );
    final row = find.text('Not applied · would lose 1 set');
    final color = tester.element(row).ws.warning;
    expect(tester.widget<Text>(row).style!.color, color);
    await tester.tap(row);
    expect(opened, 1);
  });
}
