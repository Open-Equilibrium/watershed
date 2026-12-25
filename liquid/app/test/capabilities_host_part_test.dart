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
import 'core_library.dart';
import 'focus_kit.dart';

void main() {
  late FakeHostLinks links;
  late FakeArea model;
  late List<String> notices;
  late int opened;
  CapabilitiesSync? sync;

  setUpAll(() => CoreLibrary.instance);

  setUp(() {
    links = FakeHostLinks();
    model = FakeArea({codeReview: 'Review', github: '{\n  "command": "gh"\n}'});
    notices = [];
    opened = 0;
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
      notice: notices.add,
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
    expectNone(find.textContaining('Differs'));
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
    expectOne(find.text('Offline · 1 change waits'));
    await tap(tester, find.text('Offline · 1 change waits'));
    expect(opened, 1);

    links.reach(null, online: false);
    model.config[codeReview] = 'Review three times';
    await edit(tester, s);
    expectOne(find.text('Waiting for all agent hosts'));
    semantics.dispose();
  });

  testWidgets('“Failed on Laptop” opens with ⏎ on its first key, quotes the '
      'host’s message, and Esc returns focus', (tester) async {
    final semantics = tester.ensureSemantics();
    links.hosts[laptop]!.writeError = 'permission denied (os error 13)';
    final s = await show(tester, saved: [saved('Laptop', laptop)]);

    expectOne(find.text('Failed on Laptop'));
    expectOne(find.text('Can’t write · 3 failed'));
    await tester.sendKeyEvent(.tab);
    await tester.sendKeyEvent(.enter);
    await tester.pumpAndSettle();

    expectOne(find.text('Laptop could not write Code review'));
    expectOne(find.text('Nothing changed there. This Mac has it.'));
    expectOne(find.text('permission denied (os error 13)'));
    expect(
      FocusManager.instance.primaryFocus?.context
          ?.findAncestorWidgetOfExactType<PrimaryButton>()
          ?.label,
      'Retry',
    );

    await tester.sendKeyEvent(.escape);
    await tester.pumpAndSettle();
    expectNone(find.text('Laptop could not write Code review'));
    expect(
      FocusManager.instance.primaryFocus?.context
          ?.findAncestorWidgetOfExactType<ChromeButton>()
          ?.label,
      'Failed on Laptop',
    );

    await tap(tester, button('Failed on Laptop'));
    await tap(tester, find.widgetWithText(SecondaryButton, 'Agent hosts'));
    expect(opened, 1);

    links.hosts[laptop]!.writeError = null;
    await tap(tester, button('Failed on Laptop'));
    await tap(tester, find.widgetWithText(PrimaryButton, 'Retry'));
    await tester.pumpAndSettle();
    expectNone(find.text('Failed on Laptop'));
    expectOne(find.bySemanticsLabel('Code review: on all agent hosts'));
    expect(s.foot, isEmpty);
    semantics.dispose();
  });

  testWidgets('“Differs on Build” shows the compact diff; Overwrite asks '
      'first with it, and Take over needs no dialog', (tester) async {
    final s = await show(
      tester,
      saved: [saved('Laptop', laptop), saved('Build', build)],
      item: 'id-github',
    );
    links.hosts[build]!.blocks[github] = '{\n  "command": "gh2"\n}';
    links.reach(laptop, online: false);
    await s.retry(build);
    await tester.pumpAndSettle();

    await tap(tester, button('Differs on Build'));
    expectOne(find.text('Build has a different github.json'));
    expectOne(find.bySemanticsLabel('Take over from Build'));
    expectOne(find.text('− Workspace'));
    expectOne(find.text('+ Build'));
    expect(find.textContaining('"gh2"'), findsOneWidget);
    expectNone(find.text('2'));
    expectOne(
      find.text(
        'Take over makes Build’s version the Workspace’s and sends it to This Mac and Laptop. Overwrite gives Build the Workspace’s version again.',
      ),
    );

    await tap(tester, find.widgetWithText(SecondaryButton, 'Overwrite Build…'));
    expectOne(find.text('Overwrite github.json on Build?'));
    expectOne(
      find.text(
        'Build’s change is not kept. It gets the Workspace’s version again:',
      ),
    );
    for (final change in [
      r'removed:   "command": "gh"',
      r'added:   "command": "gh2"',
    ]) {
      expect(find.bySemanticsLabel(RegExp(change)), findsOneWidget);
    }
    await tap(tester, find.text('Cancel'));
    expect(links.hosts[build]!.blocks[github], '{\n  "command": "gh2"\n}');

    await tap(tester, button('Differs on Build'));
    await tap(tester, find.widgetWithText(SecondaryButton, 'Overwrite Build…'));
    await tap(tester, find.widgetWithText(DangerButton, 'Overwrite Build'));
    expect(links.hosts[build]!.blocks[github], '{\n  "command": "gh"\n}');
    expectNone(find.text('Differs on Build'));

    links.hosts[build]!.blocks[github] = '{\n  "command": "gh3"\n}';
    await s.retry(build);
    await tester.pumpAndSettle();
    await tap(tester, button('Differs on Build'));
    await tap(tester, find.widgetWithText(SecondaryButton, 'Take over'));
    expectNone(find.byType(Dialog));
    expect(model.config[github], '{\n  "command": "gh3"\n}');
    expect(
      notices.last,
      'Took over “github.json” from “Build”. Laptop gets it when it is back.',
    );
  });

  testWidgets('a server only on a host: Take over or Remove, which asks '
      'first', (tester) async {
    final s = await show(
      tester,
      saved: [saved('Build', build)],
      item: hostOnlyId(deploy),
    );
    links.hosts[build]!.blocks[deploy] = '{"url":"https://deploy"}';
    await s.retry(build);
    await tester.pumpAndSettle();

    await tap(tester, button('Differs on Build'));
    expectOne(find.text('deploy.json is only on Build'));
    await tap(
      tester,
      find.widgetWithText(SecondaryButton, 'Remove from Build…'),
    );
    expectOne(find.text('Remove deploy.json from Build?'));
    expectOne(
      find.text(
        'Build’s Claude Code and Codex stop using it. The Workspace never had it, so History cannot bring it back.',
      ),
    );
    await tap(tester, find.widgetWithText(DangerButton, 'Remove from Build'));

    expect(links.hosts[build]!.blocks.containsKey(deploy), isFalse);
    expectNone(find.text('Differs on Build'));
  });

  testWidgets('two hosts differ: one block per host, each with its keys', (
    tester,
  ) async {
    final s = await show(
      tester,
      saved: [saved('Laptop', laptop), saved('Build', build)],
      item: 'id-github',
    );
    links.hosts[build]!.blocks[github] = '{"command":"b"}';
    links.hosts[laptop]!.blocks[github] = '{"command":"l"}';
    await s.retry();
    await tester.pumpAndSettle();

    await tap(tester, button('Differs on 2 hosts'));
    expectOne(find.text('2 agent hosts have a different github.json'));
    expect(find.widgetWithText(SecondaryButton, 'Take over'), findsNWidgets(2));
    expectOne(find.widgetWithText(SecondaryButton, 'Overwrite Laptop…'));
    expectOne(find.widgetWithText(SecondaryButton, 'Overwrite Build…'));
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
