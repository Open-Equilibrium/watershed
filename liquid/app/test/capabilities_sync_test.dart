import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent_hosts/agent_hosts.dart';
import 'package:liquid/src/capabilities/check.dart';
import 'package:liquid/src/capabilities/sync.dart';
import 'package:liquid/src/rust/api/capabilities.dart';
import 'package:liquid/src/rust/api/capabilities_area.dart';
import 'package:liquid/src/rust/api/capability_sets.dart';
import 'package:liquid/src/rust/api/thread_tools.dart';

import 'capabilities_host_fake.dart';

import 'package:liquid/src/text.dart';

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

typedef _Leaving = ({
  FakeHostLinks links,
  AgentHostsController hosts,
  String address,
});

Future<void> _unfollow(_Leaving at) => at.hosts.follow(at.address, other);

Future<void> _remove(_Leaving at) => at.hosts.remove(
  at.hosts.value.hosts.firstWhere((host) => host.address == at.address),
);

Future<void> _goOffline(_Leaving at) async =>
    at.links.reach(at.address, online: false);

void main() {
  late FakeHostLinks links;
  late FakeArea model;
  late AgentHostsController hosts;
  late List<String> notices;
  late List<Object> failures;
  late DateTime now;
  CapabilitiesSync? sync;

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

  Future<void> settle(WidgetTester tester) async {
    for (var i = 0; i < 5; i++) {
      await tester.pump();
    }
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
  });

  testWidgets(
    'a change to a capability set alone goes to the hosts, also while '
    'an entry is held back, and a host that refuses it says so',
    (tester) async {
      model.sets = _sets(name: 'Everyday');
      final s = start(saved: [saved('Laptop', laptop)]);
      await s.start();
      await settle(tester);
      expect(links.hosts[laptop]!.sets, model.sets);

      model
        ..sets = _sets()
        ..reviews = () async => [
          BridgeCodeReview(code: FakeArea.idOf(github), action: 'a1', line: 1),
        ];
      s.edited();
      await tester.pump(const Duration(seconds: 1));
      await settle(tester);
      expect(links.hosts[null]!.sets, model.sets);
      expect(links.hosts[laptop]!.sets, model.sets);

      links.hosts[laptop]!.setsError = 'Two capability sets share the name.';
      s.edited();
      await tester.pump(const Duration(seconds: 1));
      await settle(tester);
      final result = hosts.capabilitiesResults.value[laptop]!;
      expect(result.failed, isTrue);
      expect(result.message, 'Two capability sets share the name.');

      model.sets = _sets(name: 'Team', defaultSet: 's1');
      s.edited();
      await tester.pump(const Duration(seconds: 1));
      await settle(tester);
      expect(s.foot.single.name, 'Laptop');
      expect(s.foot.single.kind, FootKind.failed);
      expect(s.foot.single.text, 'Can’t write');
    },
  );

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
    final s = start(saved: [saved('Laptop', laptop)]);
    await s.start();
    await settle(tester);
    model.config[codeReview] = 'Review twice';
    final slow = model.stallExport = Completer();
    s.edited();
    await tester.pump(const Duration(seconds: 1));
    model.config[codeReview] = 'Review three times';
    s.edited();
    await tester.pump(const Duration(seconds: 1));
    await settle(tester);

    slow.complete();
    await settle(tester);
    expect(links.hosts[laptop]!.blocks[codeReview], 'Review three times');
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

    testWidgets('is imported while a clash elsewhere keeps the Workspace from '
        'being sent, and goes to the other hosts once that is mended', (
      tester,
    ) async {
      final s = await changed(tester);
      model.exportError = 'Two skills have the name review.';
      await s.importFrom(laptop);
      await settle(tester);
      expect(model.config[github], theirs);
      expect(s.questions, isEmpty);
      expect(notices.single, 'Imported 1 change from “Laptop”.');
      expect(failures, everyElement(model.exportError));
      expect(failures, isNotEmpty);
      expect(links.hosts[null]!.blocks[github], ours);

      final sent = links.applied.length;
      await s.retry(laptop);
      links.reach(null, online: false);
      links.reach(null, online: true);
      await settle(tester);
      expect(links.applied, hasLength(sent));

      model.exportError = null;
      await edited(tester);
      expect(links.hosts[null]!.blocks[github], theirs);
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

    testWidgets('is replaced also when the answer of its host was lost', (
      tester,
    ) async {
      final s = await changed(tester);
      links.losesAnswer = true;
      await s.replaceOn(laptop);
      expect(links.hosts[laptop]!.blocks[github], ours);
      expect(s.questions, isEmpty);
    });

    testWidgets('is not imported over a Workspace version the person did not '
        'see', (tester) async {
      final s = await changed(tester);
      final question = s.questions.single;
      model.config[github] = '{"command":"gh2"}';
      await expectLater(s.import(question), throwsA(anything));
      await settle(tester);
      expect(model.config[github], '{"command":"gh2"}');
      expect(links.hosts[laptop]!.blocks[github], theirs);

      await edited(tester);
      expect(s.questions.single.ours[github], '{"command":"gh2"}');
      expect(s.questions.single.newer, {github});
      await s.importFrom(laptop);
      expect(model.config[github], theirs);
    });

    testWidgets('cannot be replaced while a clash keeps the Workspace from '
        'being sent, and the reason is said', (tester) async {
      final s = await changed(tester);
      model.exportError = 'Two skills have the name review.';
      await edited(tester);
      await expectLater(
        s.replaceOn(laptop),
        throwsA(
          isA<AgentHostsError>().having(
            (error) => messageOf(error),
            'message',
            model.exportError,
          ),
        ),
      );
      expect(links.hosts[laptop]!.blocks[github], theirs);
      expect(s.foundOn(laptop), {github});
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

    testWidgets('to an item Liquid holds back is neither asked about nor '
        'shown', (tester) async {
      final s = await changed(tester);
      model.reviews = () async => [
        BridgeCodeReview(code: FakeArea.idOf(github), action: 'a1', line: 1),
      ];
      await edited(tester);
      expect(s.questions, isEmpty);
      expect(s.resultOf(github).states, isEmpty);
      model.config[github] = '{"command":"gh2"}';
      links.reach(laptop, online: false);
      await edited(tester);
      expect(s.resultOf(github).states, isEmpty);
      expect(links.hosts[laptop]!.blocks[github], theirs);
    });

    testWidgets('on two hosts is asked about per host, and an import renews '
        'the other question', (tester) async {
      links.following[build] = studio;
      final s = start(saved: [saved('Laptop', laptop), saved('Build', build)]);
      await s.start();
      await settle(tester);
      links.hosts[laptop]!.blocks[github] = theirs;
      links.hosts[build]!.blocks[github] = '{"command":"other"}';
      await s.retry();
      expect(
        [for (final asked in s.questions) asked.name],
        ['Laptop', 'Build'],
      );

      await s.importFrom(laptop);
      await settle(tester);
      final left = s.questions.single;
      expect(left.name, 'Build');
      expect(left.ours[github], theirs);
      expect(links.hosts[build]!.blocks[github], '{"command":"other"}');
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

    testWidgets('keeps its own version of a block that was to be overwritten '
        'on the first one', (tester) async {
      final s = start(saved: [saved('Laptop', laptop)]);
      await s.start();
      await settle(tester);
      links.hosts[laptop]!.blocks[github] = '{"command":"gh2"}';
      await s.retry(laptop);
      expect(s.resultOf(github).differs.single.name, 'Laptop');

      final question = s.questions.single;
      links.replace(laptop, FakeHost({github: theirs}));
      await settle(tester);
      await expectLater(s.replace(question), throwsStateError);
      await s.retry(laptop);

      expect(links.hosts[laptop]!.blocks[github], theirs);
      final differs = s.resultOf(github).differs.single.state as Differs;
      expect(hostVersion(differs.report), theirs);
    });

    testWidgets('keeps its own version when the first one was taken over', (
      tester,
    ) async {
      final s = start(saved: [saved('Laptop', laptop)]);
      await s.start();
      await settle(tester);
      links.hosts[laptop]!.blocks[github] = '{"command":"gh2"}';
      await s.retry(laptop);

      final stall = model.stallExport = Completer();
      final taking = s.importFrom(laptop);
      await settle(tester);
      links.replace(laptop, FakeHost({github: theirs}));
      stall.complete();
      await taking;
      await settle(tester);

      expect(model.config[github], '{"command":"gh2"}');
      expect(links.hosts[laptop]!.blocks[github], theirs);
    });

    testWidgets('keeps its own configuration when it answers during the first '
        'import', (tester) async {
      model = FakeArea()..stallImport = Completer();
      final mine = {codeReview: 'Review', github: '{"command":"gh"}'};
      links.hosts[null] = FakeHost({...mine});
      links.hosts[laptop] = FakeHost({...mine});
      final s = start(saved: [saved('Laptop', laptop)]);
      unawaited(s.start());
      await settle(tester);
      expect(model.log, ['import from This Mac']);

      links.replace(laptop, FakeHost({github: theirs}));
      model.stallImport!.complete();
      await settle(tester);

      expect(links.hosts[laptop]!.blocks[github], theirs);
      expect(s.resultOf(github).differs.single.name, 'Laptop');
    });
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

  testWidgets('a Workspace change that arrives while a host is being moved to '
      'the Area is not sent in the round decided before it', (tester) async {
    const byFolder = BridgeFollows(workspace: folder, name: 'Studio North');
    links.following[laptop] = byFolder;
    final stall = links.stallFollow[laptop] = Completer();
    final s = start(saved: [saved('Laptop', laptop, follows: byFolder)]);
    unawaited(s.start());
    await settle(tester);

    model.config[github] = '{"command":"agent"}';
    model.reviews = () async => [
      BridgeCodeReview(code: FakeArea.idOf(github), action: 'a1', line: 1),
    ];
    s.edited();
    await tester.pump(const Duration(seconds: 1));
    await settle(tester);

    stall.complete();
    await settle(tester);
    expect(links.hosts[laptop]!.blocks[github], '{"command":"gh"}');
    expect(links.hosts[laptop]!.blocks[codeReview], 'Review');
  });

  testWidgets('a read that fails after an edit goes to the failure handler', (
    tester,
  ) async {
    final s = start(saved: [saved('Laptop', laptop)]);
    await s.start();
    await settle(tester);

    model.readError = StateError('bridge closed');
    s.edited();
    await tester.pump(const Duration(seconds: 1));
    await settle(tester);

    expect(failures.single, isA<StateError>());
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
        instructions: [entry('p1', .instruction, 'Code review')],
        skills: [
          BridgeSkillEntry(
            id: 's1',
            name: 'budget-check',
            description: 'Checks budgets',
            byName: false,
            files: [entry('c1', .skillCode, 'scripts/check.py')],
          ),
        ],
        mcpServers: [entry('m1', .mcpServer, 'github.json')],
        liquidSkills: const [liquidSkill],
        githubLinks: const [],
        started: false,
        sets: const [],
        clis: const [],
        folders: const [],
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
    expect(items.items.map((item) => item.code), [
      <String>{},
      {'c1'},
      {'m1'},
    ]);
    expect(items.liquidSkills, [liquidSkill]);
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

    testWidgets('asks too when it was switched here from another Workspace '
        'while Liquid runs, and again for sets that came since', (
      tester,
    ) async {
      final s = start(saved: [saved('Laptop', laptop)]);
      await s.start();
      await settle(tester);
      expect(links.applied, [null, laptop]);

      await hosts.follow(laptop, other);
      links.hosts[laptop]!.sets = _sets();
      await settle(tester);
      expect(s.foot, isEmpty);
      await hosts.follow(laptop, studio);
      await settle(tester);
      expect(asked(laptop), startsWith('1 capability set of Laptop'));
      expect(links.applied, [null, laptop]);

      links.hosts[laptop]!.sets = _sets(more: const [_review]);
      hosts.capabilitiesResults.value[laptop]!.apply!();
      await settle(tester);
      expect(asked(laptop), startsWith('2 capability sets of Laptop'));
      expect(links.applied, [null, laptop]);
    });

    testWidgets('asks when it comes back with sets it did not have', (
      tester,
    ) async {
      final s = start(saved: [saved('Laptop', laptop)]);
      await s.start();
      await settle(tester);
      links.reach(laptop, online: false);
      links.hosts[laptop]!.sets = _sets();
      links.reach(laptop);
      await settle(tester);
      expect(asked(laptop), startsWith('1 capability set of Laptop'));
      expect(links.applied, [null, laptop]);
    });

    testWidgets('is asked about a set whose creation was undone, but not '
        'about one this Workspace deleted', (tester) async {
      model
        ..sets = _sets(more: const [_review])
        ..deletedSets.add('old');
      links.up.remove(laptop);
      links.hosts[laptop]!.sets = _sets(
        more: const [
          _review,
          BridgeHostSet(
            id: 'old',
            name: 'Old',
            skills: [],
            servers: [],
            tools: [],
          ),
        ],
      );
      final s = start(saved: [saved('Laptop', laptop)]);
      await s.start();
      await settle(tester);
      model.sets = _sets();
      s.edited();
      await tester.pump(const Duration(milliseconds: 600));
      await settle(tester);
      expect(_idsOn(links.hosts[null]!), ['s1']);
      links.reach(laptop);
      await settle(tester);
      expect(asked(laptop), startsWith('1 capability set of Laptop'));
      expect(_idsOn(links.hosts[laptop]!), ['s1', 's2', 'old']);
    });

    testWidgets('gets the Workspace together with its own sets once a person '
        'adds them, which an undo takes back', (tester) async {
      model = FakeArea({codeReview: 'Review'})..sets = _sets(servers: []);
      const linear = '{"url":"linear"}';
      links.hosts[laptop] =
          FakeHost({server('linear'): linear, deploy: '{"command":"spare"}'})
            ..sets = const BridgeHostSets(
              defaultSet: 't1',
              sets: [
                BridgeHostSet(
                  id: 't1',
                  name: 'Ops',
                  skills: [],
                  servers: ['linear', 'gone'],
                  tools: [],
                ),
                BridgeHostSet(
                  id: 's1',
                  name: 'x',
                  skills: [],
                  servers: [],
                  tools: [],
                ),
              ],
              skills: [],
              servers: [],
              liquidSkills: [],
            );
      model.left = const [BridgeSetLeft(name: 'Ops', entry: 'gone')];
      final s = start(saved: [saved('Laptop', laptop)]);
      await s.start();
      await settle(tester);
      expect(links.applied, [null]);
      expect(asked(laptop), startsWith('1 capability set of Laptop'));

      final add = hosts.capabilitiesResults.value[laptop]!.addSets!;
      add();
      add();
      await settle(tester);

      expect(model.log, ['add sets of Laptop']);
      expect(
        notices.single,
        'Took over 1 MCP server and 1 capability set from “Laptop”. Left out of '
        'the sets, as Laptop does not have it: gone (Ops).',
      );
      for (final address in [null, laptop]) {
        expect(_idsOn(links.hosts[address]!), ['s1', 't1']);
        expect(links.hosts[address]!.blocks[server('linear')], linear);
      }
      expect(links.hosts[laptop]!.blocks[codeReview], 'Review');
      expect(s.foundOn(laptop), {deploy});

      model
        ..sets = _sets(servers: [])
        ..config.remove(server('linear'));
      await edited(tester);
      expect(asked(laptop), startsWith('1 capability set of Laptop'));
      expect(_idsOn(links.hosts[laptop]!), ['s1', 't1']);
      expect(links.hosts[laptop]!.blocks[server('linear')], linear);
    });

    testWidgets('keeps its own item when the Workspace got one of that name '
        'just before its sets are added', (tester) async {
      const own = '{"command":"own"}';
      model = FakeArea({codeReview: 'Review'})..sets = _sets(servers: []);
      links.hosts[laptop] = FakeHost({deploy: own})
        ..sets = const BridgeHostSets(
          sets: [
            BridgeHostSet(
              id: 't1',
              name: 'Ops',
              skills: [],
              servers: ['deploy'],
              tools: [],
            ),
          ],
          skills: [],
          servers: [],
          liquidSkills: [],
        );
      final s = start(saved: [saved('Laptop', laptop)]);
      await s.start();
      await settle(tester);
      model.create(deploy, '{"command":"ours"}');
      hosts.capabilitiesResults.value[laptop]!.addSets!();
      await settle(tester);

      expect(notices.single, 'Took over 1 capability set from “Laptop”.');
      expect(_idsOn(links.hosts[laptop]!), ['s1', 't1']);
      expect(links.hosts[laptop]!.blocks[deploy], own);
      expect(s.stateOf(laptop, deploy), isA<Differs>());
    });

    testWidgets('keeps its sets and stops asking when they are added while a '
        'clash keeps the Workspace from being sent', (tester) async {
      model.sets = _sets(servers: []);
      links.hosts[laptop]!.sets = _theirs;
      final s = start(saved: [saved('Laptop', laptop)]);
      await s.start();
      await settle(tester);
      expect(asked(laptop), isNotNull);

      model.exportError = 'Two skills have the name review.';
      hosts.capabilitiesResults.value[laptop]!.addSets!();
      await settle(tester);
      expect(asked(laptop), isNull);
      links.reach(laptop, online: false);
      links.reach(laptop, online: true);
      await settle(tester);
      expect(_idsOn(links.hosts[laptop]!), ['t1']);
      expect(_idsOn(links.hosts[null]!), ['s1']);

      model.exportError = null;
      await edited(tester);
      for (final address in [null, laptop]) {
        expect(_idsOn(links.hosts[address]!), ['s1', 't1']);
      }
    });

    testWidgets('keeps asking when its sets could not be added, and says why', (
      tester,
    ) async {
      links.hosts[laptop]!.sets = _sets();
      model.importError = StateError('at most 64 capability sets');
      final s = start(saved: [saved('Laptop', laptop)]);
      await s.start();
      await settle(tester);
      hosts.capabilitiesResults.value[laptop]!.addSets!();
      await settle(tester);

      expect(notices.single, startsWith('Could not add the sets of Laptop. '));
      expect(notices.single, contains('at most 64 capability sets'));
      expect(asked(laptop), startsWith('1 capability set of Laptop'));
      expect(links.applied, [null]);
    });

    testWidgets('is asked again when another device undoes the take-over of '
        'its sets', (tester) async {
      model = FakeArea();
      links.hosts[laptop]!.sets = _theirs;
      final s = start(saved: [saved('Laptop', laptop)]);
      links.up.remove(null);
      await s.start();
      await settle(tester);
      expect(links.applied, [laptop]);
      model.config[codeReview] = 'Review';
      await edited(tester);
      expect(links.applied, [laptop, laptop]);

      model.sets = null;
      await edited(tester);
      expect(asked(laptop), startsWith('1 capability set of Laptop'));
      expect(_idsOn(links.hosts[laptop]!), ['t1']);
    });
  });

  group('first open', () {
    testWidgets('started empty, the hosts keep what they have, ask about their '
        'sets, and get what is made from then on', (tester) async {
      model = FakeArea();
      links.hosts[null] = FakeHost({codeReview: 'Mine'});
      links.hosts[laptop] = FakeHost({codeReview: 'Theirs'})..sets = _theirs;
      final s = start(saved: [saved('Laptop', laptop)]);
      await s.start();
      await settle(tester);
      expect(links.applied, isEmpty);

      await s.firstOpen!.startEmpty!();
      await settle(tester);
      expect(s.firstOpen, isNull);
      expect(model.log, ['start empty']);
      expect(links.applied, [null]);
      expect(links.hosts[null]!.blocks[codeReview], 'Mine');
      expect(s.foundOn(null), {codeReview});
      expect(
        hosts.capabilitiesResults.value[laptop]!.message,
        startsWith('1 capability set of Laptop'),
      );
      hosts.capabilitiesResults.value[laptop]!.apply!();
      await settle(tester);
      expect(links.hosts[laptop]!.blocks[codeReview], 'Theirs');

      sync!.dispose();
      final again = start(saved: [saved('Laptop', laptop)]);
      await again.start();
      await settle(tester);
      expect(again.firstOpen, isNull);
      model.create(deploy, '{"url":"x"}');
      await edited(tester);
      for (final address in [null, laptop]) {
        expect(links.hosts[address]!.blocks[deploy], '{"url":"x"}');
      }

      model
        ..config = {}
        ..started = false;
      await edited(tester);
      expect(again.firstOpen!.hosts, hasLength(2));
    });

    final mine = {codeReview: 'Review', github: '{"command":"gh"}'};
    Future<void> takeOver(String? address) => sync!.firstOpen!.hosts
        .singleWhere((host) => host.address == address)
        .takeOver!();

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
      model.taken = (text) => '$text\n';
      final s = start(saved: [saved('Laptop', laptop), saved('Build', build)]);
      await s.start();
      await settle(tester);

      expect(model.log, ['import from This Mac']);
      expect(model.config.keys, unorderedEquals(mine.keys));
      expect(s.firstOpen, isNull);
      expect(
        notices.single,
        'Took over 1 instruction and 1 MCP server from “This Mac”. Build has '
        'the same; Laptop is compared when it is back.',
      );
      expect(links.hosts[build]!.blocks[codeReview], 'Review\n');
      expect(links.hosts[null]!.blocks[codeReview], 'Review\n');
      expect(s.resultOf(codeReview).differs, isEmpty);
      expect(s.resultOf(github).differs, isEmpty);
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

    testWidgets('a host that connects while the hosts are compared is '
        'compared too', (tester) async {
      model = FakeArea();
      links.hosts[null] = FakeHost({...mine});
      links.hosts[laptop] = FakeHost({...mine});
      links.hosts[build] = FakeHost({...mine, deploy: '{"url":"x"}'});
      links.following[build] = studio;
      links.up.remove(laptop);
      final stall = links.stallCompare[build] = Completer();
      final s = start(saved: [saved('Laptop', laptop), saved('Build', build)]);
      unawaited(s.start());
      await settle(tester);
      links.reach(laptop);
      await settle(tester);

      stall.complete();
      await settle(tester);
      expect(s.firstOpen!.hosts.map((host) => (host.name, host.differs)), [
        (thisMacName, null),
        ('Laptop', 0),
        ('Build', 1),
      ]);
    });

    testWidgets('a host’s sets come over with its configuration, and the '
        'notice says what is missing in them', (tester) async {
      model = FakeArea()
        ..left = const [
          BridgeSetLeft(name: 'Hiring', entry: 'mail'),
          BridgeSetLeft(name: 'Odd'),
        ];
      final held = _sets(defaultSet: 's1', more: const [_review]);
      links.hosts[laptop] = FakeHost({...mine})..sets = held;
      final s = start(saved: [saved('Laptop', laptop)]);
      links.up.remove(null);
      await s.start();
      await settle(tester);

      expect(s.firstOpen, isNull);
      expect(model.sets, held);
      expect(links.hosts[laptop]!.sets, held);
      expect(links.applied, [laptop]);
      expect(
        notices.single,
        'Took over 1 instruction, 1 MCP server and 1 capability set from '
        '“Laptop”. Left out of the sets, as Laptop does not have it: mail '
        '(Hiring). The capability set Odd was not taken over. This Mac is '
        'compared when it is back.',
      );
    });

    testWidgets('a host that holds only sets is taken over like any other, '
        'once even when a set is left out', (tester) async {
      model = FakeArea()..left = const [BridgeSetLeft(name: 'Odd')];
      final held = _sets(more: const [_review]);
      links.hosts[laptop]!.sets = held;
      model.refusesSets = true;
      final s = start(saved: [saved('Laptop', laptop)]);
      links.up.remove(null);
      await s.start();
      await settle(tester);

      expect(s.firstOpen, isNull);
      expect(model.log, ['import from Laptop']);
      expect(links.applied, [laptop]);
      expect(s.foot, isEmpty);
      expect(
        notices.single,
        startsWith('Took over 1 capability set from “Laptop”.'),
      );
    });

    testWidgets('a host with only sets is offered beside one that holds '
        'something else', (tester) async {
      model = FakeArea();
      links.hosts[null] = FakeHost({...mine});
      links.hosts[laptop]!.sets = _sets();
      final s = start(saved: [saved('Laptop', laptop)]);
      await s.start();
      await settle(tester);

      final page = s.firstOpen!;
      expect(model.log, isEmpty);
      expect(links.applied, isEmpty);
      expect(
        page.hosts.last.setsWarning,
        startsWith(
          '1 capability set of Laptop is taken over only from Laptop.',
        ),
      );
      await page.hosts.first.takeOver!();
      await settle(tester);
      expect(links.applied, [null, laptop]);
    });

    testWidgets('Apply reaches a host that asks while the Workspace is empty, '
        'and no host asks beside the first-open page', (tester) async {
      model.sets = _sets();
      links.hosts[laptop]!.sets = _theirs;
      final s = start(saved: [saved('Laptop', laptop)]);
      links.up.remove(null);
      await s.start();
      await settle(tester);
      final result = hosts.capabilitiesResults.value[laptop]!;
      expect(result.apply, isNotNull);
      model.config.clear();
      links.stallCompare[laptop] = Completer();
      s.edited();
      await tester.pump(const Duration(milliseconds: 600));
      await settle(tester);
      result.apply!();
      await settle(tester);
      links.stallCompare.remove(laptop)!.complete();
      await settle(tester);
      expect(links.applied, [laptop]);

      links.hosts[null] = FakeHost({...mine})..sets = _sets();
      links.hosts[laptop] = FakeHost({...mine, deploy: 'x'})..sets = _theirs;
      links.environments[laptop] = 'env-new';
      links.reach(null);
      links.reach(laptop);
      await settle(tester);
      expect(s.firstOpen, isNotNull);
      expect(s.foot, isEmpty);
    });

    testWidgets('hosts that agree are taken over from the one that has sets', (
      tester,
    ) async {
      model = FakeArea();
      links.hosts[null] = FakeHost({...mine});
      links.hosts[laptop] = FakeHost({...mine})..sets = _sets();
      final s = start(saved: [saved('Laptop', laptop)]);
      await s.start();
      await settle(tester);
      expect(s.firstOpen, isNull);
      expect(model.log, ['import from Laptop']);
      expect(_idsOn(links.hosts[null]!), ['s1']);
    });

    testWidgets('hosts that agree with sets of their own wait for the person, '
        'and each says that its sets come only with it', (tester) async {
      model = FakeArea();
      model.taken = (text) => '$text\n';
      links.hosts[null] = FakeHost({...mine})..sets = _theirs;
      links.hosts[laptop] = FakeHost({...mine})
        ..sets = _sets(more: const [_review]);
      final s = start(saved: [saved('Laptop', laptop)]);
      await s.start();
      await settle(tester);

      final page = s.firstOpen!;
      expect(model.log, isEmpty);
      expect(page.differ, isFalse);
      expect(page.hosts.map((host) => host.setsWarning), [
        '1 capability set of This Mac is taken over only from This Mac. '
            'Otherwise threads and agents that use it lose its tools until you '
            'give them a set again.',
        '2 capability sets of Laptop are taken over only from Laptop. '
            'Otherwise threads and agents that use one lose its tools until '
            'you give them a set again.',
      ]);

      await page.hosts.last.takeOver!();
      await settle(tester);
      expect(s.firstOpen, isNull);
      expect(_idsOn(links.hosts[null]!), ['s1', 's2']);
      expect(hosts.capabilitiesResults.value[null]!.apply, isNull);
      expect(links.hosts[laptop]!.blocks[codeReview], 'Review\n');
      expect(s.resultOf(codeReview).states, isEmpty);
    });

    testWidgets('a Workspace that already has sets asks before it takes a '
        'host over', (tester) async {
      model = FakeArea()..sets = _sets(name: 'Hiring');
      links.hosts[laptop] = FakeHost({...mine})..sets = _sets(name: 'Renamed');
      final s = start(saved: [saved('Laptop', laptop)]);
      links.up.remove(null);
      await s.start();
      await settle(tester);
      expect(model.log, isEmpty);
      expect(links.applied, isEmpty);
      final host = s.firstOpen!.hosts.first;
      expect(host.setsWarning, isNull);
      await host.takeOver!();
      await settle(tester);
      expect(s.firstOpen, isNull);
      expect(model.log, ['import from Laptop']);
    });

    testWidgets('a person who chose a host with only sets is asked about the '
        'other one, which stays as it is, also after a restart', (
      tester,
    ) async {
      model = FakeArea();
      links.hosts[null]!.sets = _sets();
      final other = FakeHost({...mine})..sets = _theirs;
      links.hosts[laptop] = other;
      Future<CapabilitiesSync> open() async {
        final s = start(saved: [saved('Laptop', laptop)]);
        await s.start();
        await settle(tester);
        return s;
      }

      void untouched() {
        expect(model.log, ['import from This Mac']);
        expect(links.applied, isEmpty);
        expect(links.hosts[null]!.blocks, isEmpty);
        expect(other.blocks, mine);
        expect(other.sets, _theirs);
      }

      var s = await open();
      final mac = s.firstOpen!.hosts.singleWhere((host) => host.threads);
      await mac.takeOver!();
      await settle(tester);
      untouched();
      links.reach(laptop, online: false);
      links.reach(laptop);
      await settle(tester);
      untouched();

      s.dispose();
      s = await open();
      untouched();
      final hosts = s.firstOpen!.hosts;
      expect(hosts.map((host) => (host.name, host.takeOver != null)), [
        ('Laptop', true),
        (thisMacName, false),
      ]);
      expect(hosts.first.primary, isTrue);
      expect(hosts.first.setsWarning, isNull);
      await hosts.first.takeOver!();
      await settle(tester);
      expect(s.firstOpen, isNull);
      expect(model.log.last, 'import from Laptop');
      expect(model.config.keys, unorderedEquals(mine.keys));
    });

    for (final restart in [false, true]) {
      final when = restart ? 'after a restart' : 'in the same session';

      testWidgets('an undone take-over leaves its host asking for its sets '
          '$when', (tester) async {
        model = FakeArea();
        links.hosts[null]!.sets = _sets();
        links.hosts[laptop] = FakeHost({...mine});
        final open = [saved('Laptop', laptop)];
        await start(saved: open).start();
        await settle(tester);
        await takeOver(null);
        await settle(tester);
        expect(model.sets, isNotNull);

        model.sets = null;
        if (restart) {
          sync!.dispose();
          await start(saved: open).start();
        }
        await edited(tester);
        final mac = sync!.firstOpen!.hosts.singleWhere((host) => host.threads);
        expect(mac.takeOver, isNotNull);
        expect(mac.setsWarning, startsWith('1 capability set of This Mac'));
        expect(links.applied, isEmpty);
        expect(_idsOn(links.hosts[null]!), ['s1']);
      });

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
      model = FakeArea();
      links.hosts[null]!.sets = _sets();
      links.hosts[laptop] = FakeHost({...mine});
      await start(saved: [saved('Laptop', laptop)]).start();
      await settle(tester);
      await takeOver(null);
      await settle(tester);
      expect(
        sync!.firstOpen!.hosts.map((host) => host.setsWarning),
        everyElement(isNull),
      );
      model.sets = null;
      await takeOver(laptop);
      await settle(tester);
      expect(links.applied, [laptop]);
      expect(_idsOn(links.hosts[null]!), ['s1']);
      expect(hosts.capabilitiesResults.value[null]!.apply, isNotNull);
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

    final all = {
      ...mine,
      skill('review'): {'SKILL.md': 'Run.'},
    };

    for (final restart in [false, true]) {
      final when = restart ? 'after a restart' : 'in the same session';

      testWidgets('undoing an applied take-over leaves the host all it had '
          'and asks again $when', (tester) async {
        model = FakeArea();
        links.hosts[null] = FakeHost({...all})..sets = _sets();
        await start().start();
        await settle(tester);
        expect(links.applied, [null]);
        final config = {...model.config};

        if (restart) {
          sync!.dispose();
          model
            ..config = {}
            ..sets = null;
          await start().start();
          await settle(tester);
        } else {
          await undoTakeOver(tester);
        }
        expect(links.applied, [null]);
        keeps(null, all);
        expect(_idsOn(links.hosts[null]!), ['s1']);
        expect(
          sync!.firstOpen!.hosts.single.summary,
          contains('1 instruction · 1 skill · 1 MCP server'),
        );

        model
          ..config = {...config}
          ..sets = _sets();
        await edited(tester);
        expect(sync!.firstOpen, isNull);
        keeps(null, all);
        expect(_idsOn(links.hosts[null]!), ['s1']);

        await undoTakeOver(tester);
        await takeOver(null);
        await settle(tester);
        expect(model.config, config);
        keeps(null, all);
      });

      testWidgets('what a person deleted one by one leaves the host, to the '
          'last one $when', (tester) async {
        model = FakeArea();
        links.hosts[null] = FakeHost({...mine});
        await start().start();
        await settle(tester);
        model.config.remove(github);
        model.removed.add(model.idAt(github));
        await edited(tester);
        keeps(null, {codeReview: 'Review'});

        if (restart) sync!.dispose();
        model.config.clear();
        model.removed.add(model.idAt(codeReview));
        if (restart) await start().start();
        await edited(tester);
        expect(sync!.firstOpen, isNull);
        keeps(null, {});
      });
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
      await start().start();
      await settle(tester);
      expect(sync!.firstOpen, isNull);
      keeps(null, {});
    });

    for (final restart in [false, true]) {
      testWidgets('what Liquid created leaves every host with its undo'
          '${restart ? ' after a restart' : ''}', (tester) async {
        model = FakeArea();
        links.hosts[laptop] = FakeHost({codeReview: 'Review'});
        links.up.remove(laptop);
        final open = [saved('Laptop', laptop)];
        await start(saved: open).start();
        await settle(tester);
        model.config[github] = 'x';
        await edited(tester);
        keeps(null, {github: 'x'});
        if (restart) sync!.dispose();
        model.config = {};
        if (restart) await start(saved: open).start();
        await edited(tester);
        expect(sync!.firstOpen, isNull);
        keeps(null, {});

        model.config = {codeReview: 'Review', deploy: 'y'};
        await edited(tester);
        links.reach(laptop);
        await settle(tester);
        keeps(null, {codeReview: 'Review', deploy: 'y'});
        keeps(laptop, {codeReview: 'Review', deploy: 'y'});
        if (restart) sync!.dispose();
        model.config = {deploy: 'y'};
        if (restart) await start(saved: open).start();
        await edited(tester);
        keeps(null, {deploy: 'y'});
        keeps(laptop, {codeReview: 'Review', deploy: 'y'});
        expect(sync!.resultOf(codeReview).differs.single.name, 'Laptop');
      });
    }

    for (final refused in [false, true]) {
      testWidgets('a take-over undone before its host got it back leaves the '
          'host what it had${refused ? ' when the host refused it' : ''}', (
        tester,
      ) async {
        model = FakeArea({deploy: 'y'});
        final host = links.hosts[null] = FakeHost({github: 'x'});
        await start().start();
        await settle(tester);
        if (refused) {
          host.setsError = 'full';
        } else {
          model.reviews = () async => [
            if (model.config.containsKey(github))
              BridgeCodeReview(code: model.idAt(github), action: 'a1', line: 1),
          ];
        }
        await sync!.importFrom(null);
        await settle(tester);
        host.setsError = null;
        model.config.remove(github);
        await edited(tester);
        keeps(null, {deploy: 'y', github: 'x'});
        expect(sync!.resultOf(github).differs, hasLength(1));
      });
    }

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

    for (final undone in [false, true]) {
      testWidgets('an item ${undone ? 'undone' : 'renamed'} while it is sent '
          'leaves the host', (tester) async {
        model = FakeArea({deploy: 'y'});
        await start().start();
        await settle(tester);
        model.create(instruction('Rev'), 'x');
        links.during = () async {
          model.config.remove(instruction('Rev'));
          if (!undone) {
            model.ids[instruction('Review')] = model.idAt(instruction('Rev'));
            model.config[instruction('Review')] = 'x';
          }
          sync!.edited();
        };
        await edited(tester);
        keeps(null, {deploy: 'y', instruction('Rev'): 'x'});
        await edited(tester);
        keeps(null, {deploy: 'y', if (!undone) instruction('Review'): 'x'});
      });
    }

    testWidgets('a rename to a name the host uses itself, once undone, does '
        'not cost the host its item', (tester) async {
      model = FakeArea({codeReview: 'Review'});
      links.hosts[null] = FakeHost({github: 'x', deploy: 'y'});
      await start().start();
      await settle(tester);
      await sync!.importFrom(null);
      await settle(tester);
      final id = model.ids.remove(github)!;
      for (final (from, to) in [(github, deploy), (deploy, github)]) {
        model.ids
          ..remove(from)
          ..[to] = id;
        model.config[to] = model.config.remove(from)!;
        await edited(tester);
      }
      model.config.remove(github);
      await edited(tester);
      keeps(null, {codeReview: 'Review', github: 'x', deploy: 'y'});
    });

    testWidgets('what a host holds without a record of who sent it is a '
        'difference to decide', (tester) async {
      model = FakeArea({deploy: 'y'});
      links.hosts[null] = FakeHost({...mine})..baseline = {...mine};
      await start().start();
      await settle(tester);
      keeps(null, {...mine, deploy: 'y'});
      expect(sync!.foundOn(null), hasLength(2));
      await edited(tester);
      keeps(null, {...mine, deploy: 'y'});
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

    testWidgets('an undone take-over beside something newer leaves the host '
        'what it had, as a difference to decide', (tester) async {
      model = FakeArea();
      links.hosts[null] = FakeHost({...all});
      final s = start();
      await s.start();
      await settle(tester);
      model.config[deploy] = '{"url":"x"}';
      await edited(tester);
      final taken = {...all.keys};
      model.config.removeWhere((block, _) => taken.contains(block));
      await edited(tester);

      keeps(null, {...all, deploy: '{"url":"x"}'});
      final differs = s.resultOf(codeReview).differs.single.state as Differs;
      expect(differs.report.hostText, 'Review');
      expect(s.foundOn(null), hasLength(3));
      expect(s.resultOf(skill('review')).differs, hasLength(1));

      await s.replaceOn(null);
      await settle(tester);
      keeps(null, {deploy: '{"url":"x"}'});
      expect(s.questions, isEmpty);
    });

    testWidgets('Apply on a host that asks sends nothing once Capabilities '
        'are empty', (tester) async {
      model.sets = _sets();
      links.hosts[laptop] = FakeHost({...mine})..sets = _theirs;
      links.up.remove(null);
      await start(saved: [saved('Laptop', laptop)]).start();
      await settle(tester);
      final apply = hosts.capabilitiesResults.value[laptop]!.apply!;
      model.config = {};
      sync!.edited();
      await tester.pump(const Duration(milliseconds: 500));
      apply();
      await tester.pump(const Duration(milliseconds: 100));
      await settle(tester);
      expect(links.applied, isEmpty);
      keeps(laptop, mine);
    });

    testWidgets('a choice stays with the person when every host was away', (
      tester,
    ) async {
      model = FakeArea();
      links.following[build] = studio;
      final theirs = {codeReview: 'Theirs'};
      links.hosts[laptop] = FakeHost({...mine});
      links.hosts[build] = FakeHost({...theirs});
      await start(saved: [saved('Laptop', laptop), saved('Build', build)])
          .start();
      await settle(tester);
      expect(sync!.firstOpen, isNotNull);
      links.up.removeAll([laptop, build]);
      links.connections.value++;
      await settle(tester);
      expect(sync!.firstOpen, isNull);

      links.reach(laptop);
      await settle(tester);
      expect(model.log, isEmpty);
      expect(sync!.firstOpen!.hosts.first.name, 'Laptop');
      links.reach(build);
      await settle(tester);
      expect(model.log, isEmpty);
      expect(links.applied.toSet(), {null});
      keeps(laptop, mine);
      keeps(build, theirs);
      await takeOver(build);
      await settle(tester);
      expect(model.log, ['import from Build']);
    });

    const leaving = <String, Future<void> Function(_Leaving)>{
      'follows another Workspace': _unfollow,
      'is removed': _remove,
      'goes offline': _goOffline,
    };

    Future<void> askAbout(WidgetTester tester, List<String> joining) async {
      model = FakeArea()..sets = _sets();
      links.following[build] = studio;
      links.up.removeAll(joining);
      await start(saved: [saved('Laptop', laptop), saved('Build', build)])
          .start();
      await settle(tester);
      links.applied.clear();
      for (final address in joining) {
        links.hosts[address] = FakeHost({...mine, server(address): 'x'});
        links.reach(address);
      }
      await settle(tester);
      expect(sync!.firstOpen, isNotNull);
      model.sets = _sets(more: const [_review]);
      await edited(tester);
      expect(links.applied, isEmpty);
    }

    for (final MapEntry(key: how, value: leave) in leaving.entries) {
      testWidgets('the page closes and the others go on when its undecided '
          'host $how', (tester) async {
        await askAbout(tester, [laptop]);
        final stale = sync!.firstOpen!.hosts.first;
        expect(stale.name, 'Laptop');
        await leave((links: links, hosts: hosts, address: laptop));
        await stale.takeOver!();
        await settle(tester);

        expect(model.log, isEmpty);
        expect(sync!.firstOpen, isNull);
        expect(links.applied, unorderedEquals([null, build]));
        expect(_idsOn(links.hosts[null]!), ['s1', 's2']);
        expect(links.hosts[laptop]!.sets, isNull);
      });
    }

    testWidgets('two undecided hosts that leave at once close the page', (
      tester,
    ) async {
      await askAbout(tester, [laptop, build]);
      links.up.removeAll([laptop, build]);
      links.connections.value++;
      await settle(tester);
      expect(sync!.firstOpen, isNull);
      expect(links.applied, [null]);
    });

    testWidgets('a host that leaves while the hosts are compared does not '
        'stay on the page', (tester) async {
      await askAbout(tester, [laptop]);
      final stall = links.stallCompare[build] = Completer();
      await edited(tester);
      links.reach(laptop, online: false);
      stall.complete();
      await settle(tester);
      expect(sync!.firstOpen, isNull);
      expect(links.applied, unorderedEquals([null, build]));
    });

    testWidgets('an undecided host that went offline is asked about again and '
        'gets nothing before', (tester) async {
      await askAbout(tester, [laptop]);
      links.hosts[laptop]!.sets = _theirs;
      final before = {...links.hosts[laptop]!.blocks};
      links.reach(laptop, online: false);
      await settle(tester);
      links.reach(laptop);
      await settle(tester);
      expect(sync!.firstOpen!.hosts.first.name, 'Laptop');
      expect(links.applied, isNot(contains(laptop)));

      links.reach(laptop, online: false);
      await settle(tester);
      model.config[codeReview] = 'Review';
      await edited(tester);
      links.reach(laptop);
      await settle(tester);
      expect(
        hosts.capabilitiesResults.value[laptop]!.text,
        'Capabilities not applied',
      );
      expect(links.applied, isNot(contains(laptop)));
      expect(links.hosts[laptop]!.blocks, before);
      expect(links.hosts[laptop]!.sets, _theirs);
    });

    testWidgets('a choice between hosts is not made by one of them leaving', (
      tester,
    ) async {
      model = FakeArea();
      links.hosts[null] = FakeHost({...mine});
      links.hosts[laptop] = FakeHost({...mine, deploy: 'x'});
      await start(saved: [saved('Laptop', laptop)]).start();
      await settle(tester);
      links.reach(laptop, online: false);
      await settle(tester);
      expect(model.log, isEmpty);
      expect(
        sync!.firstOpen!.hosts.map(
          (host) => (host.name, host.takeOver != null),
        ),
        [(thisMacName, true), ('Laptop', false)],
      );
    });

    testWidgets('an undecided host at a new address is asked about there', (
      tester,
    ) async {
      const moved = 'ws://laptop.local:3774';
      await askAbout(tester, [laptop]);
      links
        ..hosts[moved] = links.hosts[laptop]!
        ..environments[moved] = 'env-$laptop'
        ..following[moved] = studio;
      hosts.value = hosts.value.without(laptop).added(saved('Laptop', moved));
      links.up.remove(laptop);
      await settle(tester);
      expect(sync!.firstOpen, isNull);
      expect(links.applied, isNot(contains(laptop)));
      links.reach(moved);
      await settle(tester);
      expect(sync!.firstOpen!.hosts.first.address, moved);
      expect(links.applied, isNot(contains(moved)));
    });

    testWidgets('a host that does not tell its sets waits for the person', (
      tester,
    ) async {
      model = FakeArea();
      links.hosts[laptop] = FakeHost({...mine})..readSetsError = 'no answer';
      final s = start(saved: [saved('Laptop', laptop)]);
      links.up.remove(null);
      await s.start();
      await settle(tester);

      final page = s.firstOpen!;
      expect(model.log, isEmpty);
      expect(
        page.hosts.first.setsWarning,
        'Liquid could not read whether Laptop has capability sets. They are '
        'not taken over. Threads and agents that use one lose its tools until '
        'you give them a set again.',
      );

      await page.hosts.first.takeOver!();
      await settle(tester);
      final result = hosts.capabilitiesResults.value[laptop]!;
      expect(result.failed, isTrue);
      expect(result.message, contains('no answer'));
      expect(links.applied, isEmpty);

      links.hosts[laptop]!
        ..readSetsError = null
        ..sets = _sets();
      result.retry!();
      await settle(tester);
      expect(links.applied, isEmpty);
      hosts.capabilitiesResults.value[laptop]!.apply!();
      await settle(tester);
      expect(links.applied, [laptop]);
    });

    testWidgets('a host that comes back to a first open whose import fails '
        'goes to the failure handler', (tester) async {
      model = FakeArea()..importError = StateError('refused');
      links.hosts[laptop] = FakeHost({...mine});
      links.up.remove(laptop);
      final s = start(saved: [saved('Laptop', laptop)]);
      await s.start();
      await settle(tester);

      links.reach(laptop);
      await settle(tester);

      expect(failures.single, isA<StateError>());
    });
  });
}
