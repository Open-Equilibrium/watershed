import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent_hosts/agent_hosts.dart';
import 'package:liquid/src/capabilities/sync.dart';
import 'package:liquid/src/rust/api/capabilities.dart';
import 'package:liquid/src/rust/api/capabilities_area.dart';

import 'capabilities_fakes.dart';

void main() {
  late FakeHostLinks links;
  late FakeArea model;
  late AgentHostsController hosts;
  late List<String> notices;
  late DateTime now;
  CapabilitiesSync? sync;

  CapabilitiesSync start({
    List<SavedAgentHost> saved = const [],
    String? active,
    bool Function(String itemId)? heldBack,
  }) {
    hosts = agentHosts(links, hosts: saved, active: active);
    final made = CapabilitiesSync(
      hosts: hosts,
      model: model,
      folder: folder,
      notice: notices.add,
      clock: () => now,
    );
    if (heldBack != null) made.heldBack = heldBack;
    return sync = made;
  }

  Future<void> settle(WidgetTester tester) async {
    for (var i = 0; i < 5; i++) {
      await tester.pump();
    }
  }

  setUp(() {
    links = FakeHostLinks();
    model = FakeArea({codeReview: 'Review', github: '{"command":"gh"}'});
    notices = [];
    now = DateTime(2026, 12, 19, 9, 10);
    links
      ..hosts[null] = FakeHost()
      ..hosts[laptop] = FakeHost()
      ..hosts[build] = FakeHost()
      ..following[null] = studio
      ..following[laptop] = studio
      ..following[build] = other
      ..up.addAll([null, laptop, build]);
  });

  tearDown(() {
    sync?.dispose();
    sync = null;
  });

  testWidgets('the Workspace goes to every host that follows it, again when '
      'an edit settles, and never to a host that follows another one', (
    tester,
  ) async {
    final s = start(
      saved: [
        saved('Laptop', laptop),
        saved('Build server', build, follows: other),
      ],
    );
    await s.start();
    await settle(tester);

    expect(links.hosts[null]!.blocks[codeReview], 'Review');
    expect(links.hosts[laptop]!.blocks[github], '{"command":"gh"}');
    expect(links.hosts[build]!.blocks, isEmpty);
    expect(s.resultOf(codeReview).states, isEmpty);
    expect(
      hosts.capabilitiesResults.value[laptop]?.text,
      'Capabilities applied 09:10',
    );
    expect(hosts.capabilitiesResults.value.containsKey(build), isFalse);

    model.config[codeReview] = 'Review twice';
    s.edited();
    await tester.pump(const Duration(milliseconds: 100));
    expect(links.hosts[laptop]!.blocks[codeReview], 'Review');
    await tester.pump(const Duration(seconds: 1));
    await settle(tester);
    expect(links.hosts[laptop]!.blocks[codeReview], 'Review twice');
    expect(links.applied.where((address) => address == build), isEmpty);
  });

  testWidgets('a host that is offline waits for the change and gets it when '
      'it is back', (tester) async {
    final s = start(saved: [saved('Laptop', laptop)]);
    await s.start();
    await settle(tester);
    links.reach(laptop, online: false);
    await settle(tester);

    model.config[codeReview] = 'Review twice';
    s.edited();
    await tester.pump(const Duration(seconds: 1));
    await settle(tester);

    final waiting = s.resultOf(codeReview).waiting.single;
    expect(waiting.name, 'Laptop');
    expect((waiting.state as Waiting).offline, isTrue);
    expect((waiting.state as Waiting).since, DateTime(2026, 12, 19, 9, 10));
    expect(s.resultOf(github).states, isEmpty);
    expect(hosts.capabilitiesResults.value[laptop]?.text, '1 change waits');
    expect(s.foot.single.text, 'Offline · 1 change waits');

    links.reach(laptop);
    await settle(tester);

    expect(links.hosts[laptop]!.blocks[codeReview], 'Review twice');
    expect(s.resultOf(codeReview).states, isEmpty);
    expect(s.foot, isEmpty);
  });

  testWidgets('a change in flight is silent for 10 seconds, then waits for '
      'the host that has not answered', (tester) async {
    final s = start(saved: [saved('Laptop', laptop)]);
    await s.start();
    await settle(tester);
    links.stall = Completer();

    model.config[codeReview] = 'Review twice';
    s.edited();
    await tester.pump(const Duration(seconds: 1));
    await tester.pump(const Duration(seconds: 9));
    expect(s.resultOf(codeReview).states, isEmpty);

    await tester.pump(const Duration(seconds: 1));
    final waiting = s.resultOf(codeReview).waiting;
    expect(waiting.map((host) => host.name), [thisMacName, 'Laptop']);
    expect((waiting.first.state as Waiting).offline, isFalse);

    links.stall!.complete();
    await settle(tester);
    expect(s.resultOf(codeReview).states, isEmpty);
  });

  testWidgets('a host that cannot write reports the failure with its message '
      'until a retry succeeds; other hosts are not held back', (tester) async {
    links.hosts[laptop]!.writeError = 'permission denied (os error 13)';
    final s = start(saved: [saved('Laptop', laptop)]);
    await s.start();
    await settle(tester);

    final failed = s.resultOf(codeReview).failed.single;
    expect(failed.name, 'Laptop');
    expect((failed.state as Failed).message, 'permission denied (os error 13)');
    expect(links.hosts[null]!.blocks[codeReview], 'Review');
    expect(s.foot.single.text, 'Can’t write · 3 failed');
    final result = hosts.capabilitiesResults.value[laptop]!;
    expect(result.text, 'Capabilities failed 09:10');
    expect(result.failed, isTrue);
    expect(result.message, 'permission denied (os error 13)');

    links.hosts[laptop]!.writeError = null;
    now = DateTime(2026, 12, 19, 11, 24);
    result.retry!();
    await settle(tester);

    expect(links.hosts[laptop]!.blocks[codeReview], 'Review');
    expect(s.resultOf(codeReview).states, isEmpty);
    expect(
      hosts.capabilitiesResults.value[laptop]?.text,
      'Capabilities applied 11:24',
    );
  });

  testWidgets('an item held back keeps the version each host has, while the '
      'rest goes out', (tester) async {
    var held = false;
    final s = start(
      saved: [saved('Laptop', laptop)],
      heldBack: (id) => held && id == FakeArea.idOf(codeReview),
    );
    await s.start();
    await settle(tester);

    held = true;
    model.config[codeReview] = 'Broken';
    model.config[github] = '{"command":"gh2"}';
    s.edited();
    await tester.pump(const Duration(seconds: 1));
    await settle(tester);

    expect(links.hosts[laptop]!.blocks[codeReview], 'Review');
    expect(links.hosts[laptop]!.blocks[github], '{"command":"gh2"}');
    expect(s.resultOf(codeReview).states, isEmpty);

    held = false;
    model.config[codeReview] = 'Fixed';
    s.edited();
    await tester.pump(const Duration(seconds: 1));
    await settle(tester);
    expect(links.hosts[laptop]!.blocks[codeReview], 'Fixed');
  });

  testWidgets('after a restart an item held back keeps each host’s version '
      'and a host’s own change still differs, while the rest goes out', (
    tester,
  ) async {
    final written = {codeReview: 'Review', github: '{"command":"gh"}'};
    links
      ..following[build] = studio
      ..hosts[laptop] = (FakeHost({...written})..baseline = {...written})
      ..hosts[build] = (FakeHost({...written, codeReview: 'Review by hand'})
        ..baseline = {...written});
    model.config[codeReview] = 'Broken';
    model.config[github] = '{"command":"gh2"}';
    final s = start(
      saved: [saved('Laptop', laptop), saved('Build', build)],
      heldBack: (id) => id == FakeArea.idOf(codeReview),
    );
    await s.start();
    await settle(tester);

    expect(links.hosts[laptop]!.blocks[codeReview], 'Review');
    expect(links.hosts[build]!.blocks[codeReview], 'Review by hand');
    expect(links.hosts[laptop]!.blocks[github], '{"command":"gh2"}');
    expect(links.hosts[build]!.blocks[github], '{"command":"gh2"}');
    expect(s.resultOf(codeReview).differs.single.name, 'Build');
  });

  testWidgets('a host’s own change differs until it is taken over, which '
      'sends it to the other hosts', (tester) async {
    links.following[build] = studio;
    final s = start(saved: [saved('Laptop', laptop), saved('Build', build)]);
    await s.start();
    await settle(tester);
    links.hosts[build]!.blocks[github] = '{"command":"gh","args":["stdio"]}';
    links.reach(laptop, online: false);

    model.config[codeReview] = 'Review twice';
    s.edited();
    await tester.pump(const Duration(seconds: 1));
    await settle(tester);

    final differs = s.resultOf(github).differs.single;
    expect(differs.name, 'Build');
    expect(s.rowMark(FakeArea.idOf(github)), 'Differs');
    expect(links.hosts[build]!.blocks[codeReview], 'Review twice');

    await s.takeOver(build, github);
    await settle(tester);

    expect(model.log, ['take over github from Build']);
    expect(model.config[github], '{"command":"gh","args":["stdio"]}');
    expect(
      links.hosts[null]!.blocks[github],
      '{"command":"gh","args":["stdio"]}',
    );
    expect(s.resultOf(github).differs, isEmpty);
    expect(
      notices.single,
      'Took over github.json from Build. Laptop gets it when it is back.',
    );
  });

  testWidgets('Overwrite gives the host the Workspace’s version again, and '
      'Remove deletes a server only the host has', (tester) async {
    links.following[build] = studio;
    final s = start(saved: [saved('Build', build)]);
    await s.start();
    await settle(tester);
    links.hosts[build]!.blocks
      ..[github] = '{"command":"other"}'
      ..[deploy] = '{"url":"https://deploy"}';
    await s.retry(build);
    await settle(tester);

    expect(s.hostOnly.single.block, deploy);
    expect(s.hostOnly.single.name, 'deploy.json');
    expect(s.resultOf(deploy).differs.single.name, 'Build');

    await s.overwrite(build, github);
    await s.overwrite(build, deploy);
    await settle(tester);

    expect(links.hosts[build]!.blocks[github], '{"command":"gh"}');
    expect(links.hosts[build]!.blocks.containsKey(deploy), isFalse);
    expect(s.hostOnly, isEmpty);
    expect(s.resultOf(github).states, isEmpty);
  });

  testWidgets('a host still following the Workspace folder is moved to the '
      'Area before it gets the Workspace, and the Area id is kept', (
    tester,
  ) async {
    const byFolder = BridgeFollows(workspace: folder, name: 'Studio North');
    links.following[laptop] = byFolder;
    final s = start(saved: [saved('Laptop', laptop, follows: byFolder)]);
    await s.start();
    await settle(tester);

    expect(links.followed, contains((laptop, area)));
    expect(links.hosts[laptop]!.blocks[codeReview], 'Review');
    expect(hosts.followsOf(laptop), studio);
    expect(hosts.value.areas, {folder: area});
  });

  testWidgets('no host follows: edits wait in the Workspace', (tester) async {
    links.following[null] = other;
    final s = start();
    await s.start();
    await settle(tester);

    expect(s.foot.single.name, 'None');
    expect(s.foot.single.text, 'Edits wait in the Workspace');
    expect(links.applied, isEmpty);
  });

  test('Area items carry the names the hosts use: an instruction’s title '
      'as written, a server without .json, a skill file under its skill', () {
    BridgeCapabilityEntry entry(
      String id,
      BridgeCapabilityKind kind,
      String name,
    ) => BridgeCapabilityEntry(id: id, kind: kind, name: name);
    final items = areaItemsOf(
      BridgeCapabilityTree(
        area: area,
        instructions: [
          entry('p1', BridgeCapabilityKind.instruction, 'Code review'),
        ],
        skills: [
          BridgeSkillEntry(
            id: 's1',
            name: 'budget-check',
            description: 'Checks budgets',
            files: [
              entry('c1', BridgeCapabilityKind.skillCode, 'scripts/check.py'),
            ],
          ),
        ],
        mcpServers: [
          entry('m1', BridgeCapabilityKind.mcpServer, 'github.json'),
        ],
        liquidSkills: const [liquidSkill],
      ),
    );

    expect(items.area, area);
    expect(items.items.map((item) => item.block), [
      codeReview,
      skill('budget-check'),
      github,
    ]);
    expect(items.items.map((item) => item.name), [
      'Code review',
      'budget-check',
      'github.json',
    ]);
    expect(items.items[1].files, {'c1': 'scripts/check.py'});
    expect(items.liquidSkills, [liquidSkill]);
  });

  group('first open', () {
    final mine = {codeReview: 'Review', github: '{"command":"gh"}'};

    testWidgets('hosts that agree are taken over at once and say so', (
      tester,
    ) async {
      model = FakeArea();
      links.hosts[null] = FakeHost({
        ...mine,
        skill('liquid-apps'): {'SKILL.md': 'old'},
      });
      links.hosts[laptop] = FakeHost();
      links.hosts[build] = FakeHost({...mine});
      links.following[build] = studio;
      links.up.remove(laptop);
      final s = start(saved: [saved('Laptop', laptop), saved('Build', build)]);
      await s.start();
      await settle(tester);

      expect(model.log, ['import from This Mac']);
      expect(model.config.keys, unorderedEquals(mine.keys));
      expect(s.firstOpen, isNull);
      expect(
        notices.single,
        'Took over 1 instruction and 1 MCP server from This Mac. Build has '
        'the same; Laptop is compared when it is back.',
      );
      expect(links.hosts[build]!.blocks[codeReview], 'Review');
      expect(links.hosts[null]!.blocks[skill('liquid-apps')], {
        'SKILL.md': 'liquid',
      });
      expect(s.resultOf(skill('liquid-apps')).states, isEmpty);
    });

    testWidgets('hosts that differ open the first-open page and send nothing '
        'until one is taken over', (tester) async {
      model = FakeArea();
      links.hosts[null] = FakeHost({...mine});
      links.hosts[build] = FakeHost({
        ...mine,
        github: '{"command":"gh2"}',
        deploy: '{"url":"x"}',
      });
      links.following[build] = studio;
      links.up.remove(laptop);
      final s = start(
        saved: [saved('Laptop', laptop), saved('Build', build)],
        active: build,
      );
      await s.start();
      await settle(tester);

      final page = s.firstOpen!;
      expect(page.hosts.map((host) => host.name), [
        'Build',
        thisMacName,
        'Laptop',
      ]);
      expect(
        page.hosts[0].summary,
        'Used for threads · 1 instruction · 0 skills · 2 MCP servers',
      );
      expect(
        page.hosts[1].summary,
        '1 instruction · 0 skills · 1 MCP server · differs from Build in 2',
      );
      expect(
        page.hosts[2].summary,
        'Offline since 09:10 · compared when it is back',
      );
      expect(links.applied, isEmpty);

      await page.hosts[1].takeOver!();
      await settle(tester);

      expect(s.firstOpen, isNull);
      expect(model.log, ['import from This Mac']);
      expect(s.resultOf(github).differs.single.name, 'Build');
      expect(s.resultOf(deploy).differs.single.name, 'Build');
      expect(links.hosts[null]!.blocks[codeReview], 'Review');
    });
  });
}
