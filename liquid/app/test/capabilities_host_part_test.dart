import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent_hosts/agent_hosts.dart';
import 'package:liquid/src/capabilities/foot.dart';
import 'package:liquid/src/capabilities/host_part.dart';
import 'package:liquid/src/capabilities/sync.dart';
import 'package:liquid/src/controls.dart';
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

  Future<void> edit(WidgetTester tester, CapabilitiesSync s) async {
    s.edited();
    await tester.pump(const Duration(seconds: 1));
    await tester.pumpAndSettle();
  }

  Finder button(String label) => find.widgetWithText(ChromeButton, label);

  testWidgets('a host whose sets would be lost waits for the person, and the '
      'foot leads to where it asks', (tester) async {
    links.hosts[laptop]!.sets = const BridgeHostSets(
      sets: [
        BridgeHostSet(
          id: 's1',
          name: 'Hiring',
          skills: [],
          servers: [],
          tools: [],
        ),
      ],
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

  testWidgets('every host has it: the host part is silent', (tester) async {
    await show(tester, saved: [saved('Laptop', laptop)]);

    expectNone(find.textContaining('Waiting'));
    expectNone(find.textContaining('Failed'));
    expectNone(find.textContaining('Changed'));
    expectNone(find.text('Agent hosts'));
  });

  testWidgets('a host that is offline: “Waiting for Laptop”, and focus shows '
      'when it applies', (tester) async {
    final semantics = tester.ensureSemantics();
    final s = await show(tester, saved: [saved('Laptop', laptop)]);
    links.reach(laptop, online: false);
    model.config[codeReview] = 'Review twice';
    await edit(tester, s);

    expectOne(find.text('Waiting for Laptop'));
    expectOne(
      find.bySemanticsLabel(
        'Waiting for Laptop. Laptop is offline since 09:10; it gets this change when it is back.',
      ),
    );
    await tester.sendKeyEvent(.tab);
    await tester.pumpAndSettle();
    expectOne(
      find.text(
        'Laptop is offline since 09:10. It gets this change when it is back.',
      ),
    );
    expectOne(find.text('Laptop'));
    expectOne(find.text('Offline · changes wait'));
    await tap(tester, find.text('Offline · changes wait'));
    expect(opened, 1);

    links.reach(null, online: false);
    model.config[codeReview] = 'Review three times';
    await edit(tester, s);
    expectOne(find.text('Waiting for all agent hosts'));
    semantics.dispose();
  });

  testWidgets('“Failed on Laptop” leads to the agent hosts, and a retry that '
      'works is announced', (tester) async {
    final semantics = tester.ensureSemantics();
    links.hosts[laptop]!.writeError = 'permission denied (os error 13)';
    final s = await show(tester, saved: [saved('Laptop', laptop)]);

    expectOne(find.text('Can’t write'));
    await tester.sendKeyEvent(.tab);
    await tester.sendKeyEvent(.enter);
    expect(opened, 1);

    links.hosts[laptop]!.writeError = null;
    await s.retry(laptop);
    await tester.pumpAndSettle();
    expectNone(find.text('Failed on Laptop'));
    expectOne(find.bySemanticsLabel('Code review: on all agent hosts'));
    expect(s.foot, isEmpty);
    semantics.dispose();
  });

  testWidgets('“Changed on Build” leads to the question; with two hosts it '
      'says how many', (tester) async {
    final s = await show(
      tester,
      saved: [saved('Laptop', laptop), saved('Build', build)],
      item: 'id-github',
    );
    links.hosts[build]!.blocks[github] = '{"command":"b"}';
    await s.retry();
    await tester.pumpAndSettle();
    await tap(tester, button('Changed on Build'));
    expect(reviewed, 1);

    links.hosts[laptop]!.blocks[github] = '{"command":"l"}';
    await s.retry();
    await tester.pumpAndSettle();
    expectOne(button('Changed on 2 hosts'));
  });

  testWidgets('no host follows: the foot says edits wait and leads to the '
      'agent hosts', (tester) async {
    links.following[null] = other;
    await show(tester);

    expectOne(find.text('Agent hosts'));
    expectOne(find.text('None'));
    await tap(tester, find.text('Edits wait in the Workspace'));
    expect(opened, 1);
  });
}
