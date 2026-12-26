import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:liquid/src/agent_hosts/agent_hosts.dart';
import 'package:liquid/src/capabilities/sync.dart';
import 'package:liquid/src/rust/api/capabilities.dart';
import 'package:liquid/src/rust/api/capabilities_area.dart';
import 'package:liquid/src/rust/api/capability_sets.dart';
import 'package:liquid/src/rust/api/github.dart';
import 'package:liquid/src/rust/api/hosts.dart';
import 'package:liquid/src/rust/api/thread_tools.dart';
import 'package:liquid/src/session/backend.dart';

const laptop = 'ws://laptop:3774';
const build = 'ws://build:3774';
const area = 'area-1';
const folder = 'Workspace';
const studio = BridgeFollows(workspace: area, name: 'Studio North');
const other = BridgeFollows(workspace: 'area-2', name: 'Hiring team');

CapabilityBlock instruction(String name) => (kind: .instruction, name: name);
CapabilityBlock server(String name) => (kind: .mcpServer, name: name);
CapabilityBlock skill(String name) => (kind: .skill, name: name);

final codeReview = instruction('Code review');
final github = server('github');
final deploy = server('deploy');

const liquidSkill = BridgeSkill(
  name: 'liquid-apps',
  files: [BridgeCapabilityText(name: 'SKILL.md', text: 'liquid')],
);

const _liquid = BridgeCapabilities(
  instructions: [],
  skills: [liquidSkill],
  mcpServers: [],
);

CapabilityBlock blockAt(BridgeBlock block) =>
    (kind: block.kind, name: block.name);

class FakeHost([Map<CapabilityBlock, Object>? blocks]) {
  this : blocks = blocks ?? {};

  Map<CapabilityBlock, Object> blocks;
  final baselines = <String, Map<CapabilityBlock, Object>>{};
  final sentBy = <String, BridgeSent?>{};
  BridgeHostSets? sets;
  String? setsError;
  String? readSetsError;
  String? writeError;
  List<BridgeValueKeys> values = const [];
  Map<CapabilityBlock, List<String>> deletes = const {};
  int revision = 7;

  set baseline(Map<CapabilityBlock, Object> baseline) =>
      baselines[area] = baseline;

  BridgeSent? get sent => sentBy[area];

  set sent(BridgeSent? sent) => sentBy[area] = sent;

  BridgeApplyReport plan(
    Map<CapabilityBlock, Object> desired, {
    List<BridgeBlockReport> seen = const [],
    Set<CapabilityBlock> leave = const {},
    BridgeCapabilities? sending,
    String workspace = area,
    required bool write,
  }) {
    final changed = [
      for (final report in seen)
        if (!sameVersion(blocks[blockOf(report)], hostVersion(report)) ||
            report.deletes != null &&
                !listEquals(
                  report.deletes!.env,
                  deletes[blockOf(report)] ?? [],
                ))
          report.name,
    ];
    if (changed.isNotEmpty) {
      throw 'Changed on this agent host since it was shown: '
          '${changed.join(', ')}. Nothing was replaced.';
    }
    final overwrite = {
      ...seen.map(blockOf),
      if (write) ...desired.keys.where(versionsOf(_liquid).containsKey),
    };
    final newer = <CapabilityBlock>{};
    final baseline = baselines[workspace] ?? const {};
    final target = {...blocks};
    final next = {...baseline};
    final reports = <BridgeBlockReport>[];
    final differing = <CapabilityBlock>{};
    void put(Map<CapabilityBlock, Object> map, CapabilityBlock at, Object? v) =>
        v == null ? map.remove(at) : map[at] = v;
    for (final block in {...blocks.keys, ...baseline.keys, ...desired.keys}) {
      final (h, b, d) = (blocks[block], baseline[block], desired[block]);
      final BridgeBlockState state;
      if (sameVersion(h, d)) {
        put(next, block, d);
        state = .applied;
      } else if (overwrite.contains(block) ||
          sameVersion(h, b) && !leave.contains(block)) {
        put(target, block, d);
        put(next, block, d);
        state = !write
            ? .pending
            : writeError == null
            ? .applied
            : .failed;
      } else {
        state = .differs;
        differing.add(block);
        if (b != null && !sameVersion(b, d)) newer.add(block);
        if (leave.contains(block)) put(next, block, h == null ? d : null);
      }
      if (h == null && d == null) continue;
      reports.add(
        BridgeBlockReport(
          kind: block.kind,
          name: block.name,
          state: state,
          error: state == .failed ? writeError : null,
          hostText: state == .differs && h is String ? h : null,
          hostFiles: state == .differs && h is Map<String, String>
              ? [
                  for (final MapEntry(:key, :value) in h.entries)
                    BridgeCapabilityText(name: key, text: value),
                ]
              : null,
          deletes: state == .differs && block.kind == .mcpServer
              ? BridgeValueKeys(
                  server: block.name,
                  env: deletes[block] ?? const [],
                  headers: const [],
                )
              : null,
        ),
      );
    }
    if (write && writeError == null) {
      blocks = target;
      baselines[workspace] = next;
      if (sending != null) {
        sets = sending.sets;
        sentBy[workspace] = switch (sending.sent) {
          final sent? => _recorded(sent, differing, sentBy[workspace]),
          null => null,
        };
      }
    }
    return BridgeApplyReport(
      revision: revision,
      blocks: reports,
      newer: [
        for (final block in newer)
          BridgeBlock(kind: block.kind, name: block.name),
      ],
      values: values,
    );
  }

  BridgeSent _recorded(
    BridgeSent sent,
    Set<CapabilityBlock> differing,
    BridgeSent? before,
  ) {
    final had = {...?before?.own};
    final lost = {
      for (final entry in sent.blocks)
        if (differing.contains(blockAt(entry.block))) entry.id,
    };
    return BridgeSent(
      workspace: sent.workspace,
      blocks: [
        for (final entry in sent.blocks)
          if (blocks.containsKey(blockAt(entry.block)) &&
              !differing.contains(blockAt(entry.block)))
            entry,
      ],
      own: [
        for (final id in sent.own)
          if (had.contains(id) || !lost.contains(id)) id,
      ],
    );
  }
}

final _noCommand = RegExp(r'"command":\s*""');

class FakeHostLinks() implements AgentHostLinks {
  final hosts = <String?, FakeHost>{};
  final up = <String?>{};
  final environments = <String?, String>{};
  final following = <String?, BridgeFollows>{};
  final followed = <(String?, String)>[];
  final applied = <String?>[];
  Completer<void>? stall;
  bool losesAnswer = false;
  Future<void> Function()? during;
  final stallCompare = <String?, Completer<void>>{};
  final stallFollow = <String?, Completer<void>>{};

  @override
  final ValueNotifier<int> connections = ValueNotifier(0);

  final githubStatuses = <String?, BridgeGitHubStatus>{};

  void reach(String? address, {bool online = true}) {
    if (online) {
      up.add(address);
    } else {
      up.remove(address);
    }
    connections.value++;
  }

  @override
  HostBackend host(String? address, [String? environment]) =>
      _LinkedHost(this, address, environment);

  @override
  bool online(String? address) => up.contains(address);

  @override
  String? environmentOf(String? address) =>
      up.contains(address) ? environments[address] ?? 'env-$address' : null;

  FakeHost _on(String? address, [String? environment]) {
    if (!up.contains(address)) throw StateError('not connected');
    if (environment != null && environment != environmentOf(address)) {
      throw StateError('another host');
    }
    return hosts[address]!;
  }

  void replace(String? address, FakeHost host) {
    reach(address, online: false);
    hosts[address] = host;
    environments[address] = 'env-new';
    reach(address);
  }

  BridgeCheck Function(String text) answer = (_) =>
      const BridgeCheck(checked: true, diagnostics: []);

  final versionsOn = <String?, BridgeVersions>{};
  final fixes = <String, List<String>>{};
  final asked = <(String?, String)>[];
  final threadsOn = <String?, Map<String, int>>{};
  Completer<void>? stallFix;

  final toolsOn = <String?, List<BridgeServerTools>>{};
  final looks = <(String?, String)>[];
  Completer<void>? stallTools;
  Object? toolsError;
  BridgeServerTools Function(String server)? look;

  @override
  Future<void> connect(String? address) async {}

  @override
  void disconnect(String address) {}

  @override
  Future<String?> startOn(String? address) async => null;
}

class _LinkedHost(
  final FakeHostLinks links,
  final String? address,
  final String? environment,
) implements HostBackend {
  @override
  Future<BridgeFollows?> capabilitiesFollows() async =>
      links.following[address];

  @override
  Future<void> capabilitiesFollow(BridgeFollows follows) async {
    await links.stallFollow[address]?.future;
    links._on(address, environment);
    links.followed.add((address, follows.workspace));
    links.following[address] = follows;
  }

  @override
  Future<BridgeApplyReport> capabilitiesApply(
    BridgeFollows follows,
    BridgeCapabilities desired,
    List<BridgeBlockReport> seen,
    List<BridgeBlock> leave,
  ) async {
    final host = links._on(address, environment);
    final before = links.following[address]?.workspace;
    if (before != null && before != follows.workspace) {
      throw StateError('This agent host follows another Workspace');
    }
    links.applied.add(address);
    await links.stall?.future;
    links.following[address] = follows;
    if (host.setsError case final error?) throw error;
    final report = host.plan(
      versionsOf(desired),
      seen: seen,
      leave: {...leave.map(blockAt)},
      sending: desired,
      workspace: follows.workspace,
      write: true,
    );
    if (links.losesAnswer) {
      links.losesAnswer = false;
      throw StateError('The connection was lost.');
    }
    return report;
  }

  @override
  Future<BridgeApplyReport> capabilitiesCompare(
    String workspace,
    BridgeCapabilities desired,
  ) async {
    final host = links._on(address, environment);
    await links.stallCompare[address]?.future;
    return host.plan(versionsOf(desired), workspace: workspace, write: false);
  }

  @override
  Future<BridgeCapabilities> capabilitiesCurrent() async {
    final host = links._on(address, environment);
    final held = capabilitiesOf(
      host.blocks,
      sent: host.sentBy[links.following[address]?.workspace ?? area],
    );
    final change = links.during;
    links.during = null;
    await change?.call();
    return held;
  }

  @override
  Future<BridgeGitHubStatus> githubStatus() async =>
      links.githubStatuses[address] ??
      const BridgeGitHubStatus(state: .signedIn, login: 'akim');

  @override
  Future<BridgeCheck> capabilitiesCheck(
    String file,
    String text, {
    required bool mcpServer,
  }) async {
    links._on(address, environment);
    return mcpServer && _noCommand.hasMatch(text)
        ? const BridgeCheck(
            checked: true,
            diagnostics: [
              BridgeDiagnostic(
                line: 1,
                message: 'An MCP server needs a command.',
              ),
            ],
          )
        : links.answer(text);
  }

  @override
  Future<BridgeVersions> capabilitiesVersions() async {
    links._on(address, environment);
    return links.versionsOn[address] ??
        const BridgeVersions(check: true, servers: []);
  }

  @override
  Future<void> capabilitiesSetVersionCheck(bool on) async {
    links._on(address, environment);
    links.versionsOn[address] = BridgeVersions(
      check: on,
      servers: links.versionsOn[address]?.servers ?? const [],
    );
  }

  @override
  Future<List<String>> capabilitiesFixVersion(String server) async {
    links.asked.add((address, server));
    await links.stallFix?.future;
    links._on(address, environment);
    return links.fixes[server] ?? (throw StateError('no registry'));
  }

  @override
  Future<List<BridgeServerTools>> capabilitiesServerTools() async {
    links._on(address, environment);
    final tools = links.toolsOn[address] ?? const <BridgeServerTools>[];
    if (links.toolsError case final error?) throw error;
    await links.stallTools?.future;
    return tools;
  }

  @override
  Future<BridgeServerTools> capabilitiesLookUpTools(String server) async {
    links._on(address, environment);
    links.looks.add((address, server));
    final seen = links.look!(server);
    links.toolsOn[address] = [
      for (final held in links.toolsOn[address] ?? const <BridgeServerTools>[])
        if (held.server != server) held,
      seen,
    ];
    return seen;
  }

  @override
  Future<BridgeFollowedSets> capabilitiesSets() async {
    final host = links._on(address, environment);
    if (host.readSetsError case final error?) throw StateError(error);
    return BridgeFollowedSets(
      workspace: links.following[address]?.workspace,
      sets: host.sets,
    );
  }

  @override
  Future<Map<String, int>> capabilitiesSetThreads() async {
    links._on(address, environment);
    return links.threadsOn[address] ?? const {};
  }

  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

class FakeArea([Map<CapabilityBlock, Object>? config])
    implements CapabilitiesModel {
  this : config = config ?? {};

  Map<CapabilityBlock, Object> config;
  BridgeHostSets? sets;
  bool started = false;
  final deletedSets = <String>{};
  final ids = <CapabilityBlock, String>{};
  final removed = <String>{};
  int _made = 0;
  late void Function() undoTakeOver;
  List<BridgeSetLeft> left = const [];
  bool refusesSets = false;
  final log = <String>[];
  final files = <CapabilityBlock, Map<String, String>>{};
  Future<List<BridgeCodeReview>> Function() reviews = () async => const [];
  String Function(String text) taken = (text) => text;
  Completer<void>? stallExport;
  Completer<void>? stallImport;
  Object? readError;
  Object? importError;
  Object? exportError;

  static String idOf(CapabilityBlock block) => 'id-${block.name}';

  String idAt(CapabilityBlock block) => ids[block] ?? idOf(block);

  void create(CapabilityBlock block, Object version) {
    config[block] = version;
    ids[block] = 'made-${_made++}';
  }

  @override
  Future<AreaItems> items({bool fresh = false}) async {
    if (readError case final error?) throw error;
    return AreaItems(
      area: area,
      items: [
        for (final block in config.keys)
          AreaItem(
            idAt(block),
            block,
            shownName(block),
            files: files[block] ?? const {},
            code: {if (block.kind == .mcpServer) idAt(block)},
          ),
      ],
      liquidSkills: const [liquidSkill],
      started: started,
    );
  }

  @override
  Future<BridgeCapabilities> export() async {
    if (exportError case final error?) throw error;
    final read = capabilitiesOf(
      {...config, ...versionsOf(_liquid)},
      sets: sets,
      sent: _sent({
        for (final block in config.keys) block: idAt(block),
        for (final block in versionsOf(_liquid).keys) block: null,
      }),
    );
    final stall = stallExport;
    stallExport = null;
    await stall?.future;
    return read;
  }

  @override
  Future<List<BridgeCodeReview>> codeReviews() => reviews();

  Object _taken(Object version) => version is String ? taken(version) : version;

  @override
  Future<void> takeOver(
    String host,
    BridgeCapabilities shown,
    List<BridgeBlockReport> found,
  ) async {
    final seen = versionsOf(shown);
    final changed = [
      for (final report in found)
        if (!sameVersion(config[blockOf(report)], seen[blockOf(report)]))
          report.name,
    ];
    if (changed.isNotEmpty) {
      throw 'Changed in the Workspace since it was shown: '
          '${changed.join(', ')}. Nothing was imported.';
    }
    log.add(
      'import ${found.map((report) => report.name).join(', ')} '
      'from $host',
    );
    final before = (config: {...config}, ids: {...ids});
    final gone = <String>{};
    for (final report in found) {
      final block = blockOf(report);
      final version = hostVersion(report);
      if (version == null) {
        gone.add(idAt(block));
        config.remove(block);
        ids.remove(block);
      } else if (config.containsKey(block)) {
        config[block] = _taken(version);
      } else {
        create(block, _taken(version));
      }
    }
    removed.addAll(gone);
    undoTakeOver = () {
      config = before.config;
      ids
        ..clear()
        ..addAll(before.ids);
      removed.removeAll(gone);
    };
  }

  @override
  Future<bool> untouched() async =>
      log.isEmpty && _made == 0 && config.isEmpty && sets == null;

  @override
  Future<ForHost> forHost({
    required Set<CapabilityBlock> held,
    required BridgeSent? sent,
    required BridgeSent sending,
    required Set<CapabilityBlock> overwritten,
  }) async {
    final wanted = {
      for (final entry in sending.blocks) blockAt(entry.block): entry.id,
    };
    final ours = sent?.workspace == area ? sent : null;
    final before = {
      for (final entry in ours?.blocks ?? const <BridgeSentBlock>[])
        blockAt(entry.block): entry.id,
    };
    final had = {...?ours?.own};
    final known = {...config.keys.map(idAt), ...removed, ...wanted.values};
    bool left(CapabilityBlock block) =>
        held.contains(block) &&
        (!before.containsKey(block) ||
            had.contains(before[block]) && !known.contains(before[block]));
    return (
      leave: {
        for (final block in held)
          if (left(block) &&
              (!wanted.containsKey(block) || before.containsKey(block)))
            block,
      }.difference(overwritten),
      sent: _sent(
        wanted,
        own: {
          ...had.where(known.contains),
          for (final MapEntry(key: block, value: id) in wanted.entries)
            if (left(block)) ?id,
        },
      ),
    );
  }

  BridgeSent _sent(
    Map<CapabilityBlock, String?> ids, {
    Set<String> own = const {},
  }) => BridgeSent(
    workspace: area,
    blocks: [
      for (final MapEntry(key: block, value: id) in ids.entries)
        BridgeSentBlock(
          block: BridgeBlock(kind: block.kind, name: block.name),
          id: id,
        ),
    ],
    own: [...own],
  );

  @override
  Future<Set<String>> unknownSets(Set<String> ids) async => ids.difference({
    ...deletedSets,
    for (final set in sets?.sets ?? const <BridgeHostSet>[]) set.id,
  });

  @override
  Future<BridgeTakenOver> import(
    String host,
    BridgeCapabilities desired,
  ) async {
    log.add('import from $host');
    await stallImport?.future;
    if (importError case final error?) throw error;
    config = {};
    versionsOf(desired)
        .forEach((block, version) => create(block, _taken(version)));
    if (desired.sets case final taken?
        when taken.sets.isNotEmpty && !refusesSets) {
      sets = taken;
    }
    return _takenOver(config.keys);
  }

  @override
  Future<BridgeTakenOver> addSets(
    String host,
    BridgeCapabilities desired,
  ) async {
    log.add('add sets of $host');
    if (importError case final error?) throw error;
    final added = desired.sets!.sets;
    final used = {
      for (final set in added) ...[
        for (final name in set.skills) skill(name),
        for (final name in set.servers) server(name),
      ],
    };
    final created = <CapabilityBlock>[];
    versionsOf(desired).forEach((block, version) {
      if (used.contains(block) && !config.containsKey(block)) {
        create(block, _taken(version));
        created.add(block);
      }
    });
    sets = BridgeHostSets(
      defaultSet: sets?.defaultSet,
      sets: [...?sets?.sets, ...added],
      skills: const [],
      servers: const [],
      liquidSkills: const [],
    );
    return _takenOver(created);
  }

  BridgeTakenOver _takenOver(Iterable<CapabilityBlock> created) =>
      BridgeTakenOver(
        created: _sent({for (final block in created) block: idAt(block)})
            .blocks,
        left: left,
      );

  @override
  Future<void> startEmpty() async {
    log.add('start empty');
    started = true;
  }
}

extension Decisions on CapabilitiesSync {
  HostQuestion? questionOn(String? address) =>
      questions.where((question) => question.address == address).firstOrNull;

  Future<void> replaceOn(String? address) => replace(questionOn(address)!);

  Future<void> importFrom(String? address) => import(questionOn(address)!);

  Set<CapabilityBlock> foundOn(String? address) => {
    ...?questionOn(address)?.found.map(blockOf),
  };
}

class FakeBridge() implements AgentHostBridge {
  @override
  Future<void> forget(String address) async {}

  @override
  Future<BridgePairing> pair(String address, String code) =>
      throw UnimplementedError();

  @override
  Future<BridgeReach> reach(String? address) async => .connected;
}

SavedAgentHost saved(String name, String address, {BridgeFollows? follows}) =>
    SavedAgentHost(
      name: name,
      address: address,
      client: 'liquid',
      follows: follows ?? studio,
    );

AgentHostsController agentHosts(
  FakeHostLinks links, {
  List<SavedAgentHost> hosts = const [],
  String? active,
}) => AgentHostsController(
  settings: AgentHostsSettings([
    for (final host in hosts) host.copyWith(active: host.address == active),
  ]),
  bridge: FakeBridge(),
  save: (_) async {},
  links: links,
  workspaces: () => (all: const [studio, other], current: studio),
);
