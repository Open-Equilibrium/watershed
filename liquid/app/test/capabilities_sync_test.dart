import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent_hosts/agent_hosts.dart';
import 'package:liquid/src/capabilities/check.dart';
import 'package:liquid/src/capabilities/sync.dart';
import 'package:liquid/src/rust/api/capabilities.dart';
import 'package:liquid/src/rust/api/capabilities_area.dart';
import 'package:liquid/src/rust/api/capability_sets.dart';
import 'package:liquid/src/rust/api/thread_tools.dart';
import 'package:liquid/src/text.dart';

import 'capabilities_host_fake.dart';

BridgeHostSets _sets({
  String name = 'Hiring',
  String? defaultSet,
  List<String> servers = const ['github'],
  List<BridgeHostSet> more = const [],
  List<BridgeToolChoice> tools = const [],
  List<BridgeSetEntry> catalog = const [
    BridgeSetEntry(name: 'github', id: 'm1'),
    BridgeSetEntry(name: 'linear', id: 'm2'),
  ],
}) => BridgeHostSets(
  defaultSet: defaultSet,
  sets: [
    BridgeHostSet(
      id: 's1',
      name: name,
      skills: [],
      servers: servers,
      tools: tools,
    ),
    ...more,
  ],
  skills: [],
  servers: catalog,
  liquidSkills: const [],
);

const _review = BridgeHostSet(
  id: 's2',
  name: 'Review',
  skills: [],
  servers: [],
  tools: [],
);

final _theirs = BridgeHostSets(
  sets: const [
    BridgeHostSet(
      id: 't1',
      name: 'Hiring',
      skills: [],
      servers: ['github'],
      tools: [],
    ),
  ],
  skills: const [],
  servers: const [],
  liquidSkills: const [],
);

List<String> _idsOn(FakeHost host) => [
  for (final set in host.sets!.sets) set.id,
];

void main() {
  late FakeHostLinks links;

  late FakeArea model;

  late AgentHostsController hosts;

  late List<String> notices;

  late List<Object> failures;

  late DateTime now;

  CapabilitiesSync? sync;

  CapabilitiesResult resultOn(String? address) =>
      hosts.capabilitiesResults.value[address]!;

  Future<void> settle(WidgetTester tester) async {
    for (var i = 0; i < 5; i++) {
      await tester.pump();
    }
  }

  Future<void> reach(
    WidgetTester tester,
    String? address, {
    bool online = true,
  }) async {
    links.reach(address, online: online);
    await settle(tester);
  }

  CapabilitiesSync start({
    List<SavedAgentHost> saved = const [],
    String? active,
    CodeChecks? checks,
  }) {
    hosts = agentHosts(links, hosts: saved, active: active);
    final made = CapabilitiesSync(
      hosts: hosts,
      model: model,
      folder: folder,
      notice: notices.add,
      failed: failures.add,
      checks: checks,
      clock: () => now,
    );
    return sync = made;
  }

  Future<CapabilitiesSync> opened(
    WidgetTester tester, {
    List<SavedAgentHost>? saved,
    String? active,
    CodeChecks? checks,
    bool dropThisMacBeforeStart = false,
  }) async {
    final made = start(
      saved: saved ?? [laptopHost],
      active: active,
      checks: checks,
    );
    if (dropThisMacBeforeStart) links.up.remove(null);
    await made.start();
    await settle(tester);
    return made;
  }

  Future<void> edited(WidgetTester tester) async {
    sync!.edited();
    await tester.pump(const Duration(milliseconds: 600));
    await settle(tester);
  }

  setUp(() {
    links = FakeHostLinks();
    model = FakeArea({codeReview: 'Review', github: '{"command":"gh"}'});
    notices = [];
    failures = [];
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

    links.stall = Completer();
    model.config[codeReview] = 'Review thrice';
    s.edited();
    await tester.pump(const Duration(seconds: 1));
    await tester.pump(const Duration(seconds: 10));
    final waiting = s.resultOf(codeReview).waiting;
    expect(waiting.map((host) => host.name), [thisMacName, 'Laptop']);
    links.stall!.complete();
    await settle(tester);

    model.readError = StateError('bridge closed');
    await edited(tester);
    expect(failures.single, isA<StateError>());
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
    expect(hosts.capabilitiesResults.value[laptop]?.text, 'Changes wait');
    expect(s.foot.single.text, 'Offline · changes wait');

    links.reach(laptop);
    await settle(tester);

    expect(links.hosts[laptop]!.blocks[codeReview], 'Review twice');
    expect(s.resultOf(codeReview).states, isEmpty);
    expect(s.foot, isEmpty);
  });

  testWidgets('a capability set change alone waits for an offline host like '
      'any other change', (tester) async {
    Future<void> change(BridgeHostSets to) async {
      model.sets = to;
      sync!.edited();
      await tester.pump(const Duration(seconds: 1));
      await settle(tester);
    }

    String? result() => hosts.capabilitiesResults.value[laptop]?.text;

    model.sets = _sets();
    final s = start(saved: [saved('Laptop', laptop)]);
    await s.start();
    await settle(tester);
    links.reach(laptop, online: false);
    await settle(tester);
    await change(_sets());
    expect(result(), 'Capabilities applied 09:10');

    BridgeToolChoice only(List<String> tools) => BridgeToolChoice(
      server: 'github',
      mode: .selected,
      tools: [
        for (final tool in tools) BridgeToolSwitch(name: tool, enabled: true),
      ],
    );
    await change(
      _sets(
        tools: [
          only(['read']),
        ],
      ),
    );
    expect(result(), 'Changes wait');
    await change(_sets());
    expect(result(), 'Capabilities applied 09:10');

    await change(_sets(servers: ['github', 'linear']));
    expect(result(), 'Changes wait');
    expect(s.foot.single.text, 'Offline · changes wait');

    const release = BridgeHostSet(
      id: 's2',
      name: 'Release',
      skills: [],
      servers: [],
      tools: [],
    );
    await change(_sets(servers: [], more: [release], defaultSet: 's2'));
    expect(result(), 'Changes wait');

    await change(_sets(servers: []));
    links.reach(laptop);
    await settle(tester);
    expect(links.hosts[laptop]!.sets, model.sets);
    expect(result(), 'Capabilities applied 09:10');
    expect(s.foot, isEmpty);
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
    expect(s.foot.single.text, 'Can’t write');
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

  testWidgets('after a restart a script whose check has not answered or '
      'fails keeps each host’s version, while the rest goes out, and a '
      'host’s own change is asked about once it passes', (tester) async {
    final written = {codeReview: 'Review', github: '{"command":"gh"}'};
    links
      ..following[build] = studio
      ..hosts[laptop] = (FakeHost({...written})..baseline = {...written})
      ..hosts[build] = (FakeHost({...written, github: '{"command":"mine"}'})
        ..baseline = {...written});
    model.config[codeReview] = 'Review twice';
    model.config[github] = '{"command":"gh" oops';
    final answer = Completer<void>();
    final checks = CodeChecks(
      hosts: () => [
        CheckHost(thisMacName, (file, text, mcpServer) async {
          await answer.future;
          return text.contains('oops')
              ? const BridgeCheck(
                  checked: true,
                  diagnostics: [BridgeDiagnostic(line: 1, message: 'bad')],
                )
              : const BridgeCheck(checked: true, diagnostics: []);
        }),
      ],
    );
    final s = start(
      saved: [saved('Laptop', laptop), saved('Build', build)],
      checks: checks,
    );
    await s.start();
    await settle(tester);

    expect(links.hosts[laptop]!.blocks[github], '{"command":"gh"}');
    expect(links.hosts[laptop]!.blocks[codeReview], 'Review twice');
    expect(links.hosts[build]!.blocks[codeReview], 'Review twice');

    answer.complete();
    await tester.pump(const Duration(seconds: 1));
    await settle(tester);
    expect(checks.errorsOf(FakeArea.idOf(github)), isNotEmpty);
    expect(links.hosts[laptop]!.blocks[github], '{"command":"gh"}');
    expect(s.resultOf(github).states, isEmpty);

    model.config[github] = '{"command":"gh2"}';
    s.edited();
    await tester.pump(const Duration(seconds: 1));
    await settle(tester);
    await tester.pump(const Duration(seconds: 1));
    await settle(tester);
    expect(links.hosts[laptop]!.blocks[github], '{"command":"gh2"}');
    expect(links.hosts[build]!.blocks[github], '{"command":"mine"}');
    expect(s.resultOf(github).differs.single.name, 'Build');
    s.dispose();
    sync = null;
    checks.dispose();
  });

  testWidgets('an agent’s unkept change waits for the review read and the '
      'kept version goes out; a failed read holds all code', (tester) async {
    final written = {codeReview: 'Review', github: '{"command":"gh"}'};
    links.hosts[laptop] = FakeHost({...written})..baseline = {...written};
    model.config[codeReview] = 'Review twice';
    model.config[github] = '{"command":"agent"}';
    model.sets = _sets();
    final read = Completer<List<BridgeCodeReview>>();
    model.reviews = () => read.future;
    final s = start(saved: [saved('Laptop', laptop)]);
    unawaited(s.start());
    await settle(tester);
    expect(links.applied, isEmpty);

    read.complete([
      BridgeCodeReview(code: FakeArea.idOf(github), action: 'a1', line: 1),
    ]);
    await settle(tester);
    expect(links.hosts[laptop]!.blocks[github], '{"command":"gh"}');
    expect(links.hosts[laptop]!.blocks[codeReview], 'Review twice');
    expect(links.hosts[laptop]!.sets, model.sets);

    model.reviews = () async => throw StateError('locked');
    model.config[codeReview] = 'Review three times';
    s.edited();
    await tester.pump(const Duration(seconds: 1));
    await settle(tester);
    expect(links.hosts[laptop]!.blocks[github], '{"command":"gh"}');
    expect(links.hosts[laptop]!.blocks[codeReview], 'Review three times');

    model.reviews = () async => const [];
    s.edited();
    await tester.pump(const Duration(seconds: 1));
    await settle(tester);
    expect(links.hosts[laptop]!.blocks[github], '{"command":"agent"}');
  });

  testWidgets('a slow read that started first never sends its older '
      'Workspace last', (tester) async {
    final s = await opened(tester);
    model.config[codeReview] = 'Review twice';
    final slow = model.stallExport = Completer();
    s.edited();
    await tester.pump(const Duration(seconds: 1));
    model.config[codeReview] = 'Review three times';
    await edited(tester);

    slow.complete();
    await settle(tester);
    expect(links.hosts[laptop]!.blocks[codeReview], 'Review three times');
  });

  testWidgets('a host moved off the Workspace folder gets the Area, but not '
      'what changed during the move', (tester) async {
    const byFolder = BridgeFollows(workspace: folder, name: 'Studio North');
    links.following[laptop] = byFolder;
    final stall = links.stallFollow[laptop] = Completer();
    final moving = saved('Laptop', laptop, follows: byFolder);
    unawaited(start(saved: [moving]).start());
    await settle(tester);
    model.config[github] = '{"command":"agent"}';
    model.reviews = () async => [
      BridgeCodeReview(code: FakeArea.idOf(github), action: 'a1', line: 1),
    ];
    await edited(tester);
    stall.complete();
    await settle(tester);
    expect(links.followed, contains((laptop, area)));
    expect(links.hosts[laptop]!.blocks[github], '{"command":"gh"}');
  });

  testWidgets('what changed on a host waits for one answer; the import goes to '
      'the other hosts', (tester) async {
    links.following[build] = studio;
    final s = start(saved: [saved('Laptop', laptop), saved('Build', build)]);
    await s.start();
    await settle(tester);
    links.hosts[build]!.blocks
      ..[github] = '{"command":"gh","args":["stdio"]}'
      ..[deploy] = '{"url":"x"}';
    links.reach(laptop, online: false);
    model.taken = (text) => '$text\n';

    model.config[codeReview] = 'Review twice';
    await edited(tester);

    expect(s.resultOf(github).differs.single.name, 'Build');
    expect(links.hosts[build]!.blocks[codeReview], 'Review twice');
    expect(s.foundOn(build), {github, deploy});
    expect(s.itemOf(github), FakeArea.idOf(github));
    expect(s.itemOf(deploy), isNull);
    expect(s.questions.single.others, [thisMacName, 'Laptop']);
    expect(
      hosts.capabilitiesResults.value[build]?.text,
      'Capabilities changed there',
    );

    await s.importFrom(build);
    await settle(tester);

    expect(model.log, ['import github, deploy from Build']);
    const taken = '{"command":"gh","args":["stdio"]}\n';
    for (final address in [null, build]) {
      expect(links.hosts[address]!.blocks[github], taken);
      expect(links.hosts[address]!.blocks[deploy], '{"url":"x"}\n');
    }
    expect(s.questions, isEmpty);
    expect(
      notices.single,
      'Imported 2 changes from “Build”. Laptop gets them when it is back.',
    );
  });

  group('a change on a host', () {
    const theirs = '{"command":"theirs"}';
    const ours = '{"command":"gh"}';

    Future<CapabilitiesSync> changed(
      WidgetTester tester, {
      String? to = theirs,
    }) async {
      final s = start(saved: [saved('Laptop', laptop)]);
      await s.start();
      await settle(tester);
      if (to == null) {
        links.hosts[laptop]!.blocks.remove(github);
      } else {
        links.hosts[laptop]!.blocks[github] = to;
      }
      await s.retry(laptop);
      expect(s.foundOn(laptop), {github});
      return s;
    }

    testWidgets('once imported, goes away again on every host with its undo', (
      tester,
    ) async {
      final s = await changed(tester);
      await s.importFrom(laptop);
      await settle(tester);
      expect(links.hosts[null]!.blocks[github], theirs);

      model.undoTakeOver();
      await edited(tester);
      expect(links.hosts[null]!.blocks[github], ours);
      expect(links.hosts[laptop]!.blocks[github], ours);
      expect(s.questions, isEmpty);
    });

    testWidgets('that deleted an item deletes it everywhere once imported, '
        'and its undo brings it back', (tester) async {
      final s = await changed(tester, to: null);
      expect(s.questions.single.found.single.hostText, isNull);
      await s.importFrom(laptop);
      await settle(tester);
      expect(links.hosts[null]!.blocks.containsKey(github), isFalse);

      model.undoTakeOver();
      await edited(tester);
      expect(links.hosts[null]!.blocks[github], ours);
      expect(links.hosts[laptop]!.blocks[github], ours);
    });

    testWidgets('is replaced only as the person saw it, and asked about anew '
        'when it changed again', (tester) async {
      final s = await changed(tester);
      const newer = '{"command":"newer"}';
      links.hosts[laptop]!.blocks[github] = newer;
      await expectLater(
        s.replaceOn(laptop),
        throwsA(
          isA<AgentHostsError>().having(
            (error) => messageOf(error),
            'message',
            changedAgain('Laptop'),
          ),
        ),
      );
      expect(links.hosts[laptop]!.blocks[github], newer);
      expect(s.questions.single.found.single.hostText, newer);
      expect(hosts.capabilitiesResults.value[laptop]?.failed, isFalse);

      await s.replaceOn(laptop);
      expect(links.hosts[laptop]!.blocks[github], ours);
      expect(s.questions, isEmpty);
      model.config[github] = '{"command":"gh2"}';
      await edited(tester);
      expect(links.hosts[laptop]!.blocks[github], '{"command":"gh2"}');
    });

    testWidgets('cannot be replaced while its host is away, and nothing is '
        'queued', (tester) async {
      final s = await changed(tester);
      links.reach(laptop, online: false);
      await settle(tester);
      expect(s.questions.single.offline, isTrue);
      await expectLater(s.replaceOn(laptop), throwsA(isA<AgentHostsError>()));
      now = now.add(const Duration(days: 2));
      links.reach(laptop);
      await settle(tester);
      expect(links.hosts[laptop]!.blocks[github], theirs);
      expect(s.questions.single.offline, isFalse);
      expect(s.questions.single.away, (
        from: DateTime(2026, 12, 19, 9, 10),
        to: DateTime(2026, 12, 21, 9, 10),
      ));
    });

    testWidgets('is not imported over an unseen Workspace version, nor asked '
        'about while held back', (tester) async {
      final s = await changed(tester);
      final question = s.questions.single;
      model.config[github] = '{"command":"gh2"}';
      await expectLater(s.import(question), throwsA(anything));
      expect(model.config[github], '{"command":"gh2"}');
      model.reviews = () async => [
        BridgeCodeReview(code: FakeArea.idOf(github), action: 'a1', line: 1),
      ];
      await edited(tester);
      expect(s.questions, isEmpty);
    });
  });

  group('another agent host at the same address', () {
    const theirs = '{"command":"theirs"}';

    testWidgets('gets nothing that was still on its way to the first one', (
      tester,
    ) async {
      final stall = links.stallFollow[laptop] = Completer();
      const byFolder = BridgeFollows(workspace: folder, name: 'Studio North');
      links.following[laptop] = byFolder;
      final s = start(saved: [saved('Laptop', laptop, follows: byFolder)]);
      unawaited(s.start());
      await settle(tester);
      links.following[laptop] = other;
      links.replace(laptop, FakeHost({github: theirs}));
      links.stallFollow.clear();
      stall.complete();
      await settle(tester);

      expect(links.hosts[laptop]!.blocks, {github: theirs});
      expect(links.following[laptop], other);
    });

    testWidgets('is not replaced by an answer to the first one’s question', (
      tester,
    ) async {
      final s = await opened(tester);
      links.hosts[laptop]!.blocks[github] = '{"command":"gh2"}';
      await s.retry(laptop);
      final question = s.questions.single;
      links.replace(laptop, FakeHost({github: theirs}));
      await settle(tester);
      await expectLater(s.replace(question), throwsStateError);
    });

    testWidgets('keeps its own configuration when it answers during the first '
        'import', (tester) async {
      model = FakeArea()..stallImport = Completer();
      final mine = {codeReview: 'Review', github: '{"command":"gh"}'};
      links.hosts[null] = FakeHost({...mine});
      links.hosts[laptop] = FakeHost({...mine});
      final s = start(saved: [laptopHost]);
      unawaited(s.start());
      await settle(tester);
      links.replace(laptop, FakeHost({github: theirs}));
      model.stallImport!.complete();
      await settle(tester);
      expect(s.resultOf(github).differs.single.name, 'Laptop');
    });
  });

  testWidgets('code read while no host is online is checked when a host comes '
      'online, and a failing check holds it back', (tester) async {
    final written = {codeReview: 'Review', github: '{"command":"gh"}'};
    links.hosts[laptop] = FakeHost({...written})..baseline = {...written};
    links.reach(laptop, online: false);
    model.config[github] = '{"command":"gh" oops';
    final checked = <String>[];
    final gate = Completer<void>();
    links.answer = (text) => text.contains('oops')
        ? const BridgeCheck(
            checked: true,
            diagnostics: [BridgeDiagnostic(line: 1, message: 'bad')],
          )
        : const BridgeCheck(checked: true, diagnostics: []);
    final checks = CodeChecks(
      hosts: () => [
        if (links.online(laptop))
          CheckHost('Laptop', (file, text, mcpServer) async {
            checked.add(text);
            await gate.future;
            return links
                .host(laptop)
                .capabilitiesCheck(file, text, mcpServer: mcpServer);
          }),
      ],
    );
    final s = start(saved: [saved('Laptop', laptop)], checks: checks);
    await s.start();
    await settle(tester);
    expect(checked, isEmpty);
    expect(checks.of(FakeArea.idOf(github))!.checked, isFalse);

    links.reach(laptop);
    await settle(tester);
    expect(checked, ['{"command":"gh" oops']);
    expect(links.hosts[laptop]!.blocks[github], '{"command":"gh"}');

    gate.complete();
    await settle(tester);
    expect(checks.errorsOf(FakeArea.idOf(github)), isNotEmpty);
    expect(links.hosts[laptop]!.blocks[github], '{"command":"gh"}');
    s.dispose();
    sync = null;
    checks.dispose();
  });

  group('a host that joins with sets this Workspace does not have', () {
    String? asked(String? address) =>
        hosts.capabilitiesResults.value[address]?.message;

    testWidgets('gets nothing until the person applies, while other hosts go '
        'on', (tester) async {
      links.up.remove(laptop);
      links.hosts[laptop]!.sets = _sets();
      final s = start(saved: [saved('Laptop', laptop)]);
      await s.start();
      await settle(tester);
      links.reach(laptop);
      await settle(tester);

      expect(links.applied, [null]);
      expect(links.hosts[laptop]!.blocks, isEmpty);
      final result = hosts.capabilitiesResults.value[laptop]!;
      expect(result.text, 'Capabilities not applied');
      expect(result.failed, isFalse);
      expect(
        result.message,
        '1 capability set of Laptop is not in this Workspace. If you apply '
        'without adding it, threads and agents that use it lose its tools '
        'until you give them a set again.',
      );
      expect(s.foot.single.text, 'Not applied · would lose 1 set');
      expect(s.foot.single.kind, FootKind.asks);
      expect(s.resultOf(codeReview).waiting.single.name, 'Laptop');

      model.config[codeReview] = 'Newer';
      s.edited();
      await tester.pump(const Duration(milliseconds: 600));
      await settle(tester);
      expect(links.hosts[null]!.blocks[codeReview], 'Newer');
      expect(links.applied, [null, null]);

      result.apply!();
      await settle(tester);
      expect(links.hosts[laptop]!.blocks[codeReview], 'Newer');
      expect(asked(laptop), isNull);
      expect(s.foot, isEmpty);
      expect(s.resultOf(codeReview).states, isEmpty);
    });

    testWidgets('asks again when it comes back or is switched here with sets '
        'it did not have', (tester) async {
      await opened(tester);
      links.reach(laptop, online: false);
      links.hosts[laptop]!.sets = _sets();
      await reach(tester, laptop);
      expect(asked(laptop), startsWith('1 capability set of Laptop'));

      resultOn(laptop).apply!();
      await settle(tester);
      await hosts.follow(laptop, other);
      links.hosts[laptop]!.sets = _sets();
      await settle(tester);
      await hosts.follow(laptop, studio);
      await settle(tester);
      expect(asked(laptop), startsWith('1 capability set of Laptop'));
    });

    testWidgets('is asked about a set whose creation was undone', (
      tester,
    ) async {
      model.sets = _sets(more: const [_review]);
      links.up.remove(laptop);
      links.hosts[laptop]!.sets = model.sets;
      await opened(tester);
      model.sets = _sets();
      await edited(tester);
      await reach(tester, laptop);
      expect(asked(laptop), startsWith('1 capability set of Laptop'));
    });

    testWidgets('is asked again when the take-over of its sets is undone', (
      tester,
    ) async {
      model.sets = links.hosts[laptop]!.sets = _sets();
      await opened(tester);
      model.sets = null;
      await edited(tester);
      expect(asked(laptop), startsWith('1 capability set of Laptop'));
    });

    testWidgets('keeps asking when its sets could not be added, and its own '
        'item of a name the Workspace just got', (tester) async {
      const own = '{"command":"own"}';
      links.hosts[laptop] = FakeHost({deploy: own})
        ..sets = _sets(servers: ['deploy']);
      model.importError = StateError('at most 64 capability sets');
      await opened(tester);
      resultOn(laptop).addSets!();
      await settle(tester);
      expect(links.applied, [null]);

      model
        ..importError = null
        ..create(deploy, '{"command":"ours"}');
      resultOn(laptop).addSets!();
      await settle(tester);
      expect(links.hosts[laptop]!.blocks[deploy], own);
    });
  });

  group('first open', () {
    final mine = {codeReview: 'Review', github: '{"command":"gh"}'};
    Future<void> takeOver(String? address) => sync!.firstOpen!.hosts
        .singleWhere((host) => host.address == address)
        .takeOver!();

    testWidgets('hosts that differ open the first-open page and send nothing '
        'until one is taken over', (tester) async {
      model = FakeArea();
      links.hosts[null] = FakeHost({
        ...mine,
        skill('liquid-apps'): {'SKILL.md': 'old'},
      });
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

    testWidgets('a failed import on a host’s return is reported', (
      tester,
    ) async {
      model = FakeArea()..importError = StateError('refused');
      links.hosts[laptop] = FakeHost({...mine});
      links.up.remove(laptop);
      await opened(tester);
      await reach(tester, laptop);
      expect(failures.single, isA<StateError>());
    });

    testWidgets('started empty, a host is still asked about its sets', (
      tester,
    ) async {
      model = FakeArea();
      links.hosts[null] = FakeHost({codeReview: 'Mine'});
      links.hosts[laptop] = FakeHost({codeReview: 'Theirs'})..sets = _theirs;
      final s = await opened(tester);
      await s.firstOpen!.startEmpty!();
      await settle(tester);
      expect(links.applied, [null]);
    });

    testWidgets('a host that connects while the hosts are compared is '
        'compared too', (tester) async {
      model = FakeArea();
      links.hosts[null] = FakeHost({...mine});
      links.hosts[laptop] = FakeHost({deploy: '{"url":"x"}'});
      links.up.remove(laptop);
      final stall = links.stallCompare[null] = Completer();
      unawaited(start(saved: [laptopHost]).start());
      await settle(tester);
      await reach(tester, laptop);
      stall.complete();
      await settle(tester);
      expect(model.log, isEmpty);
    });

    testWidgets('a Workspace that already has sets asks before it takes a '
        'host over', (tester) async {
      model = FakeArea()..sets = _sets();
      links.hosts[laptop] = FakeHost({...mine})..sets = _sets(name: 'Renamed');
      await opened(tester, dropThisMacBeforeStart: true);
      expect(model.log, isEmpty);
    });

    testWidgets('Apply on a host that asks waits for the comparison once '
        'Capabilities are empty, and is not lost', (tester) async {
      model.sets = _sets();
      links.hosts[laptop]!.sets = _theirs;
      await opened(tester, dropThisMacBeforeStart: true);
      final apply = resultOn(laptop).apply!;
      model.config.clear();
      final stall = links.stallCompare[laptop] = Completer();
      await edited(tester);
      apply();
      await settle(tester);
      expect(links.applied, isEmpty);
      stall.complete();
      await settle(tester);
      expect(links.applied, [laptop]);
    });

    Future<void> takenFromMac(WidgetTester tester) async {
      model = FakeArea();
      links.hosts[null]!.sets = _sets();
      links.hosts[laptop] = FakeHost({...mine});
      await opened(tester);
      await takeOver(null);
      await settle(tester);
      model.sets = null;
    }

    testWidgets('an undone take-over leaves its host asking for its sets', (
      tester,
    ) async {
      await takenFromMac(tester);
      await edited(tester);
      final mac = sync!.firstOpen!.hosts.singleWhere((host) => host.threads);
      expect(mac.takeOver, isNotNull);
    });

    for (final restart in [false, true]) {
      final when = restart ? 'after a restart' : 'in the same session';

      testWidgets('sets given up for a take-over are asked about again when '
          'it is undone and redone $when', (tester) async {
        model = FakeArea();
        links.hosts[null] = FakeHost({...mine});
        links.hosts[laptop]!
          ..sets = _theirs
          ..setsError = 'full';
        final open = [saved('Laptop', laptop)];
        await start(saved: open).start();
        await settle(tester);
        await takeOver(null);
        await settle(tester);
        expect(links.applied, [null, laptop]);

        links.hosts[laptop]!.setsError = null;
        model.config = {};
        await edited(tester);
        expect(sync!.firstOpen, isNotNull);
        model.config = {...mine};
        if (restart) {
          sync!.dispose();
          await start(saved: open).start();
        }
        await edited(tester);
        expect(sync!.firstOpen, isNull);
        expect(
          hosts.capabilitiesResults.value[laptop]!.text,
          'Capabilities not applied',
        );
        expect(_idsOn(links.hosts[laptop]!), ['t1']);
      });
    }

    testWidgets('a page from before an undo gives up no sets it did not name', (
      tester,
    ) async {
      await takenFromMac(tester);
      await takeOver(laptop);
      await settle(tester);
      expect(links.applied, [laptop]);
    });

    Future<void> undoTakeOver(WidgetTester tester) async {
      model
        ..config = {}
        ..sets = null;
      await edited(tester);
    }

    void keeps(String? address, Map<CapabilityBlock, Object> blocks) {
      final held = {...links.hosts[address]!.blocks}
        ..remove(skill('liquid-apps'));
      expect(held, blocks);
    }

    testWidgets('a skill Liquid no longer ships leaves an empty host without '
        'a question', (tester) async {
      model = FakeArea();
      final old = {
        skill('liquid-old'): {'SKILL.md': 'old'},
      };
      links.hosts[null] = FakeHost({...old})
        ..baseline = {...old}
        ..sent = const BridgeSent(
          workspace: area,
          blocks: [
            BridgeSentBlock(
              block: BridgeBlock(kind: .skill, name: 'liquid-old'),
            ),
          ],
          own: [],
        );
      await opened(tester, saved: const []);
      keeps(null, {});
    });

    testWidgets('what Liquid created leaves a host with its undo', (
      tester,
    ) async {
      model = FakeArea();
      await opened(tester, saved: const []);
      model.config[github] = 'x';
      await edited(tester);
      model.config = {};
      await edited(tester);
      keeps(null, {});
    });

    testWidgets('an item undone while it is sent leaves the host', (
      tester,
    ) async {
      model = FakeArea({deploy: 'y'});
      await opened(tester, saved: const []);
      model.create(instruction('Rev'), 'x');
      links.during = () async {
        model.config.remove(instruction('Rev'));
        sync!.edited();
      };
      await edited(tester);
      await edited(tester);
      keeps(null, {deploy: 'y'});
    });

    testWidgets('what a host holds without a record of who sent it stays', (
      tester,
    ) async {
      model = FakeArea({deploy: 'y'});
      links.hosts[null] = FakeHost({...mine})..baseline = {...mine};
      await opened(tester, saved: const []);
      keeps(null, {...mine, deploy: 'y'});
    });

    testWidgets('a choice between hosts stays with the person while they leave '
        'and come back', (tester) async {
      model = FakeArea();
      links.following[build] = studio;
      links.hosts[laptop] = FakeHost({...mine});
      links.hosts[build] = FakeHost({codeReview: 'Theirs'});
      final s = await opened(
        tester,
        saved: [saved('Laptop', laptop), saved('Build', build)],
      );
      final stale = s.firstOpen!.hosts.first.takeOver!;
      links.up.removeAll([laptop, build]);
      links.connections.value++;
      await settle(tester);
      expect(s.firstOpen, isNull);
      await stale();
      await reach(tester, laptop);
      expect(model.log, isEmpty);
      expect(s.firstOpen!.hosts.first.name, 'Laptop');
    });

    testWidgets('a held-back item does not take a name its host had by itself, '
        'after a write that failed', (tester) async {
      model = FakeArea({deploy: 'y'});
      final host = links.hosts[null] = FakeHost({github: 'x'})
        ..writeError = 'full';
      await start().start();
      await settle(tester);
      await sync!.importFrom(null);
      await settle(tester);
      model
        ..create(github, 'z')
        ..reviews = () async => [
          BridgeCodeReview(code: model.idAt(github), action: 'a1', line: 1),
        ];
      host.writeError = null;
      await edited(tester);
      model.reviews = () async => const [];
      await edited(tester);
      keeps(null, {deploy: 'y', github: 'x'});
      expect(sync!.resultOf(github).differs, hasLength(1));
    });

    testWidgets('undoing a take-over keeps the source host as it is when the '
        'other host on the page leaves', (tester) async {
      model = FakeArea();
      links.hosts[null] = FakeHost({...mine});
      links.up.remove(laptop);
      links.hosts[laptop] = FakeHost({deploy: 'x'});
      await start(saved: [saved('Laptop', laptop)]).start();
      await settle(tester);
      links.reach(laptop);
      await settle(tester);
      await undoTakeOver(tester);
      links.reach(laptop, online: false);
      await settle(tester);
      expect(
        sync!.firstOpen!.hosts
            .where((host) => host.takeOver != null)
            .single
            .name,
        thisMacName,
      );
      keeps(null, mine);
    });

    testWidgets('hosts that agree are taken over, sets included, from the one '
        'that has sets', (tester) async {
      model = FakeArea();
      final held = _sets();
      links.hosts[null] = FakeHost({...mine});
      links.hosts[laptop] = FakeHost({...mine})..sets = held;
      await opened(tester);
      expect(model.log, ['import from Laptop']);
      expect(model.sets, held);
    });

    testWidgets('a set left out of a take-over is not asked about again', (
      tester,
    ) async {
      model = FakeArea()..refusesSets = true;
      links.hosts[laptop]!.sets = _sets();
      final s = await opened(tester, dropThisMacBeforeStart: true);
      expect(s.firstOpen, isNull);
    });

    testWidgets('a host with only sets says they come only with it', (
      tester,
    ) async {
      model = FakeArea();
      links.hosts[null] = FakeHost({...mine});
      links.hosts[laptop]!.sets = _sets();
      final s = await opened(tester);
      expect(
        s.firstOpen!.hosts.last.setsWarning,
        startsWith(
          '1 capability set of Laptop is taken over only from Laptop.',
        ),
      );
    });

    testWidgets('two undecided hosts that leave at once close the page', (
      tester,
    ) async {
      model = FakeArea()..sets = _sets();
      links.following[build] = studio;
      links.up.removeAll([laptop, build]);
      await opened(
        tester,
        saved: [saved('Laptop', laptop), saved('Build', build)],
      );
      links.applied.clear();
      for (final address in [laptop, build]) {
        links.hosts[address] = FakeHost({...mine, server(address): 'x'});
        links.reach(address);
      }
      await settle(tester);
      expect(sync!.firstOpen, isNotNull);
      model.sets = _sets(more: const [_review]);
      await edited(tester);
      links.up.removeAll([laptop, build]);
      links.connections.value++;
      await settle(tester);
      expect(sync!.firstOpen, isNull);
      expect(links.applied, [null]);
    });

    testWidgets('a host that leaves while the hosts are compared is not taken '
        'over', (tester) async {
      model = FakeArea();
      links.following[build] = studio;
      links.hosts[laptop] = FakeHost({...mine});
      final stall = links.stallCompare[build] = Completer();
      final s = start(saved: [saved('Laptop', laptop), saved('Build', build)]);
      unawaited(s.start());
      await settle(tester);
      links.reach(laptop, online: false);
      stall.complete();
      await settle(tester);
      expect(model.log, isEmpty);
    });

    testWidgets('a host that does not tell its sets gets nothing', (
      tester,
    ) async {
      model = FakeArea();
      links.hosts[laptop] = FakeHost({...mine})..readSetsError = 'no answer';
      final s = await opened(tester, dropThisMacBeforeStart: true);
      await s.firstOpen!.hosts.first.takeOver!();
      await settle(tester);
      expect(links.applied, isEmpty);
    });
  });
}

final laptopHost = saved('Laptop', laptop);
