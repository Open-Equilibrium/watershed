import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:liquid/src/agent_hosts/agent_hosts.dart';
import 'package:liquid/src/capabilities/sync.dart';
import 'package:liquid/src/rust/api/capabilities.dart';
import 'package:liquid/src/rust/api/capabilities_area.dart';
import 'package:liquid/src/rust/api/capability_sets.dart';
import 'package:liquid/src/rust/api/github.dart';
import 'package:liquid/src/rust/api/handoff.dart';
import 'package:liquid/src/rust/api/hosts.dart';
import 'package:liquid/src/rust/api/thread_tools.dart';

const laptop = 'ws://laptop:3774';
const build = 'ws://build:3774';
const area = 'area-1';
const folder = 'Workspace';
const studio = BridgeFollows(workspace: area, name: 'Studio North');
const other = BridgeFollows(workspace: 'area-2', name: 'Hiring team');

CapabilityBlock instruction(String name) =>
    (kind: BridgeConfigKind.instruction, name: name);
CapabilityBlock server(String name) =>
    (kind: BridgeConfigKind.mcpServer, name: name);
CapabilityBlock skill(String name) =>
    (kind: BridgeConfigKind.skill, name: name);

final codeReview = instruction('Code review');
final github = server('github');
final deploy = server('deploy');

const liquidSkill = BridgeSkill(
  name: 'liquid-apps',
  files: [BridgeCapabilityText(name: 'SKILL.md', text: 'liquid')],
);

CapabilityBlock blockAt(BridgeBlock block) =>
    (kind: block.kind, name: block.name);

class FakeHost {
  FakeHost([Map<CapabilityBlock, Object>? blocks]) : blocks = blocks ?? {};

  Map<CapabilityBlock, Object> blocks;
  Map<CapabilityBlock, Object> baseline = {};
  BridgeHostSets? sets;
  BridgeSent? sent;
  String? setsError;
  String? readSetsError;
  String? writeError;
  List<BridgeValueKeys> values = const [];

  BridgeApplyReport plan(
    Map<CapabilityBlock, Object> desired,
    Set<CapabilityBlock> overwrite, {
    Set<CapabilityBlock> leave = const {},
    BridgeCapabilities? sending,
    required bool write,
  }) {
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
        state = BridgeBlockState.applied;
      } else if (overwrite.contains(block) ||
          sameVersion(h, b) && !leave.contains(block)) {
        put(target, block, d);
        put(next, block, d);
        state = !write
            ? BridgeBlockState.pending
            : writeError == null
            ? BridgeBlockState.applied
            : BridgeBlockState.failed;
      } else {
        state = BridgeBlockState.differs;
        differing.add(block);
        if (leave.contains(block)) next.remove(block);
      }
      if (h == null && d == null) continue;
      reports.add(
        BridgeBlockReport(
          kind: block.kind,
          name: block.name,
          state: state,
          error: state == BridgeBlockState.failed ? writeError : null,
          hostText: state == BridgeBlockState.differs && h is String ? h : null,
          hostFiles:
              state == BridgeBlockState.differs && h is Map<String, String>
              ? [
                  for (final MapEntry(:key, :value) in h.entries)
                    BridgeCapabilityText(name: key, text: value),
                ]
              : null,
        ),
      );
    }
    if (write && writeError == null) {
      blocks = target;
      baseline = next;
      if (sending != null) {
        sets = sending.sets;
        sent = switch (sending.sent) {
          final sent? => _taken(sent, differing, {...?this.sent?.own}),
          null => null,
        };
      }
    }
    return BridgeApplyReport(blocks: reports, values: values);
  }

  BridgeSent _taken(
    BridgeSent sent,
    Set<CapabilityBlock> differing,
    Set<String> had,
  ) {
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

class FakeHostLinks implements AgentHostLinks {
  final hosts = <String?, FakeHost>{};
  final up = <String?>{};
  final environments = <String?, String>{};
  final following = <String?, BridgeFollows>{};
  final followed = <(String?, String)>[];
  final applied = <String?>[];
  Completer<void>? stall;
  Future<void> Function()? during;
  final stallCompare = <String?, Completer<void>>{};
  final stallFollow = <String?, Completer<void>>{};

  @override
  final ValueNotifier<int> connections = ValueNotifier(0);

  final githubStatuses = <String?, BridgeGitHubStatus>{};

  @override
  Future<BridgeGitHubStatus> githubStatus(String? address) async =>
      githubStatuses[address] ??
      const BridgeGitHubStatus(
        state: BridgeGitHubState.signedIn,
        login: 'akim',
      );

  void reach(String? address, {bool online = true}) {
    if (online) {
      up.add(address);
    } else {
      up.remove(address);
    }
    connections.value++;
  }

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

  @override
  Future<BridgeFollows?> follows(
    String? address, {
    String? environment,
  }) async => following[address];

  @override
  Future<void> follow(
    String? address,
    BridgeFollows follows, {
    String? environment,
  }) async {
    await stallFollow[address]?.future;
    _on(address, environment);
    followed.add((address, follows.workspace));
    following[address] = follows;
  }

  @override
  Future<BridgeApplyReport> apply(
    String? address,
    BridgeFollows follows,
    BridgeCapabilities desired,
    List<BridgeBlock> overwrite,
    List<BridgeBlock> leave, {
    String? environment,
  }) async {
    final host = _on(address, environment);
    final followed = following[address]?.workspace;
    if (followed != null && followed != follows.workspace) {
      throw StateError('This agent host follows another Workspace');
    }
    applied.add(address);
    await stall?.future;
    following[address] = follows;
    if (host.setsError case final error?) throw error;
    return host.plan(
      versionsOf(desired),
      {...overwrite.map(blockAt)},
      leave: {...leave.map(blockAt)},
      sending: desired,
      write: true,
    );
  }

  @override
  Future<BridgeApplyReport> compare(
    String? address,
    String workspace,
    BridgeCapabilities desired, {
    String? environment,
  }) async {
    final host = _on(address, environment);
    await stallCompare[address]?.future;
    return host.plan(versionsOf(desired), {}, write: false);
  }

  @override
  Future<BridgeCapabilities> current(
    String? address, {
    String? environment,
  }) async {
    final host = _on(address, environment);
    final held = capabilitiesOf(host.blocks, sent: host.sent);
    final change = during;
    during = null;
    await change?.call();
    return held;
  }

  BridgeCheck Function(String text) answer = (_) =>
      const BridgeCheck(checked: true, diagnostics: []);

  @override
  Future<BridgeCheck> check(
    String? address,
    String file,
    String text, {
    required bool mcpServer,
    String? environment,
  }) async {
    _on(address, environment);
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
        : answer(text);
  }

  final versionsOn = <String?, BridgeVersions>{};
  final fixes = <String, List<String>>{};
  final asked = <(String?, String)>[];
  final threadsOn = <String?, Map<String, int>>{};
  Completer<void>? stallFix;

  @override
  Future<BridgeVersions> versions(
    String? address, {
    String? environment,
  }) async {
    _on(address, environment);
    return versionsOn[address] ??
        const BridgeVersions(check: true, servers: []);
  }

  final toolsOn = <String?, List<BridgeServerTools>>{};
  final looks = <(String?, String)>[];
  Completer<void>? stallTools;
  Object? toolsError;
  BridgeServerTools Function(String server)? look;

  @override
  Future<List<BridgeServerTools>> serverTools(
    String? address, {
    String? environment,
  }) async {
    _on(address, environment);
    final tools = toolsOn[address] ?? const <BridgeServerTools>[];
    if (toolsError case final error?) throw error;
    await stallTools?.future;
    return tools;
  }

  @override
  Future<BridgeServerTools> lookUpTools(
    String? address,
    String server, {
    String? environment,
  }) async {
    _on(address, environment);
    looks.add((address, server));
    final seen = look!(server);
    toolsOn[address] = [
      for (final held in toolsOn[address] ?? const <BridgeServerTools>[])
        if (held.server != server) held,
      seen,
    ];
    return seen;
  }

  @override
  Future<void> setVersionCheck(
    String? address, {
    required bool on,
    String? environment,
  }) async {
    _on(address, environment);
    versionsOn[address] = BridgeVersions(
      check: on,
      servers: versionsOn[address]?.servers ?? const [],
    );
  }

  @override
  Future<List<String>> fixVersion(
    String? address,
    String server, {
    String? environment,
  }) async {
    asked.add((address, server));
    await stallFix?.future;
    _on(address, environment);
    return fixes[server] ?? (throw StateError('no registry'));
  }

  @override
  Future<BridgeFollowedSets> sets(
    String? address, {
    String? environment,
  }) async {
    final host = _on(address, environment);
    if (host.readSetsError case final error?) throw StateError(error);
    return BridgeFollowedSets(
      workspace: following[address]?.workspace,
      sets: host.sets,
    );
  }

  @override
  Future<Map<String, int>> setThreads(
    String? address, {
    String? environment,
  }) async {
    _on(address, environment);
    return threadsOn[address] ?? const {};
  }

  @override
  Future<void> connect(String? address) async {}

  @override
  void disconnect(String address) {}

  @override
  Future<String?> startOn(String? address) async => null;
}

class FakeArea implements CapabilitiesModel {
  FakeArea([Map<CapabilityBlock, Object>? config]) : config = config ?? {};

  Map<CapabilityBlock, Object> config;
  BridgeHostSets? sets;
  final deletedSets = <String>{};
  final ids = <CapabilityBlock, String>{};
  final removed = <String>{};
  int _made = 0;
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
            code: {if (block.kind == BridgeConfigKind.mcpServer) idAt(block)},
          ),
      ],
      liquidSkills: const [liquidSkill],
    );
  }

  @override
  Future<BridgeCapabilities> export() async {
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

  static const _liquid = BridgeCapabilities(
    instructions: [],
    skills: [liquidSkill],
    mcpServers: [],
  );

  @override
  Future<void> takeOver(String host, BridgeBlockReport block) async {
    log.add('take over ${block.name} from $host');
    final version = hostVersion(block);
    final at = blockOf(block);
    if (version == null) {
      config.remove(at);
    } else if (config.containsKey(at)) {
      config[at] = _taken(version);
    } else {
      create(at, _taken(version));
    }
  }

  @override
  Future<bool> untouched() async =>
      log.isEmpty && _made == 0 && config.isEmpty && sets == null;

  @override
  Future<ForHost> forHost({
    required Set<CapabilityBlock> held,
    required BridgeSent? sent,
    required Map<CapabilityBlock, String?> sending,
  }) async {
    final ours = sent?.workspace == area ? sent : null;
    final before = {
      for (final entry in ours?.blocks ?? const <BridgeSentBlock>[])
        blockAt(entry.block): entry.id,
    };
    final had = {...?ours?.own};
    final known = {...config.keys.map(idAt), ...removed, ...sending.values};
    bool left(CapabilityBlock block) =>
        held.contains(block) &&
        (!before.containsKey(block) ||
            had.contains(before[block]) && !known.contains(before[block]));
    return (
      leave: {
        for (final block in held)
          if (left(block) &&
              (!sending.containsKey(block) || before.containsKey(block)))
            block,
      },
      sent: _sent(
        sending,
        own: {
          ...had.where(known.contains),
          for (final MapEntry(key: block, value: id) in sending.entries)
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
  Future<List<BridgeSetLeft>> import(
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
    return left;
  }
}

class FakeBridge implements AgentHostBridge {
  @override
  Future<void> forget(String address) async {}

  @override
  Future<BridgePairing> pair(String address, String code) =>
      throw UnimplementedError();

  @override
  Future<BridgeReach> reach(String? address) async => BridgeReach.connected;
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
