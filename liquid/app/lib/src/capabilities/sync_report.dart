import 'package:flutter/foundation.dart';

import '../format.dart';
import '../rust/api/capabilities.dart';
import '../rust/api/handoff.dart';
import '../rust/api/thread_tools.dart';

typedef CapabilityBlock = ({BridgeConfigKind kind, String name});

CapabilityBlock blockOf(BridgeBlockReport report) =>
    (kind: report.kind, name: report.name);

@immutable
class AreaItem {
  const AreaItem(
    this.id,
    this.block,
    this.name, {
    this.files = const {},
    this.code = const {},
  });

  final String id;
  final CapabilityBlock block;
  final String name;
  final Map<String, String> files;
  final Set<String> code;
}

@immutable
class AreaItems {
  const AreaItems({
    required this.area,
    required this.items,
    this.liquidSkills = const [],
  });

  final String area;
  final List<AreaItem> items;
  final List<BridgeSkill> liquidSkills;
}

sealed class ItemOnHost {
  const ItemOnHost();
}

class Waiting extends ItemOnHost {
  const Waiting({required this.since, required this.offline});

  final DateTime? since;
  final bool offline;
}

class Failed extends ItemOnHost {
  const Failed(this.message);

  final String message;
}

class Differs extends ItemOnHost {
  const Differs(this.report);

  final BridgeBlockReport report;
}

typedef HostState = ({String? address, String name, ItemOnHost state});

@immutable
class HostResult {
  const HostResult(this.states, this.following);

  final List<HostState> states;
  final int following;

  List<HostState> _of<T extends ItemOnHost>() => [
    for (final state in states)
      if (state.state is T) state,
  ];

  List<HostState> get failed => _of<Failed>();

  List<HostState> get differs => _of<Differs>();

  List<HostState> get waiting => _of<Waiting>();
}

enum FootKind { none, offline, failed }

@immutable
class FootRow {
  const FootRow({
    required this.address,
    required this.name,
    required this.text,
    required this.kind,
  });

  final String? address;
  final String name;
  final String text;
  final FootKind kind;
}

typedef ConfigCounts = ({int instructions, int skills, int mcpServers});

@immutable
class FirstOpenHost {
  const FirstOpenHost({
    required this.address,
    required this.name,
    required this.threads,
    required this.primary,
    this.counts,
    this.differs,
    this.differsFrom,
    this.offlineSince,
    this.lostSets = 0,
    this.takeOver,
  });

  final String? address;
  final String name;
  final bool threads;
  final bool primary;
  final ConfigCounts? counts;
  final int? differs;
  final String? differsFrom;
  final DateTime? offlineSince;
  final int? lostSets;
  final Future<void> Function()? takeOver;

  String get summary {
    if (offlineSince case final since?) {
      return 'Offline since ${formatClock(since)} · compared when it is back';
    }
    return [
      if (threads) 'Used for threads',
      if (counts case final counts?) ...countParts(counts),
      if (differs case final differs? when differs > 0)
        'differs from $differsFrom in $differs',
    ].join(' · ');
  }
}

@immutable
class FirstOpen {
  const FirstOpen({
    required this.area,
    required this.followers,
    required this.hosts,
  });

  final String area;
  final List<String> followers;
  final List<FirstOpenHost> hosts;

  bool get differ => hosts.any((host) => (host.differs ?? 0) > 0);

  String? setsWarning(FirstOpenHost host) {
    final count = host.lostSets;
    if (count == 0) return null;
    final one = count == 1;
    final choices = hosts.where((host) => host.takeOver != null).length;
    final any = choices > 1 ? ', whichever host you choose' : '';
    final lost = count == null
        ? 'Liquid could not read whether ${host.name} has capability sets. '
              'They are'
        : '${plural(count, 'capability set')} of ${host.name} '
              '${one ? 'is' : 'are'}';
    return '$lost not taken over$any. Threads and agents that use '
        '${one ? 'it' : 'one'} lose its tools until you give them a set again.';
  }
}

Map<CapabilityBlock, Object> versionsOf(BridgeCapabilities capabilities) => {
  for (final item in capabilities.instructions)
    (kind: BridgeConfigKind.instruction, name: item.name): item.text,
  for (final skill in capabilities.skills)
    (kind: BridgeConfigKind.skill, name: skill.name): {
      for (final file in skill.files) file.name: file.text,
    },
  for (final item in capabilities.mcpServers)
    (kind: BridgeConfigKind.mcpServer, name: item.name): item.text,
};

BridgeCapabilities capabilitiesOf(
  Map<CapabilityBlock, Object> versions, {
  BridgeHostSets? sets,
}) {
  List<BridgeCapabilityText> texts(BridgeConfigKind kind) => [
    for (final MapEntry(:key, :value) in versions.entries)
      if (key.kind == kind && value is String)
        BridgeCapabilityText(name: key.name, text: value),
  ];
  return BridgeCapabilities(
    instructions: texts(BridgeConfigKind.instruction),
    skills: [
      for (final MapEntry(:key, :value) in versions.entries)
        if (key.kind == BridgeConfigKind.skill && value is Map<String, String>)
          BridgeSkill(
            name: key.name,
            files: [
              for (final file in value.entries)
                BridgeCapabilityText(name: file.key, text: file.value),
            ],
          ),
    ],
    mcpServers: texts(BridgeConfigKind.mcpServer),
    sets: sets,
  );
}

Object? hostVersion(BridgeBlockReport report) =>
    report.kind == BridgeConfigKind.skill
    ? switch (report.hostFiles) {
        final files? => {for (final file in files) file.name: file.text},
        null => null,
      }
    : report.hostText;

bool sameVersion(Object? a, Object? b) => switch ((a, b)) {
  (final Map<String, String> a, final Map<String, String> b) => mapEquals(a, b),
  _ => a == b,
};

String shownName(CapabilityBlock block) => switch (block.kind) {
  BridgeConfigKind.mcpServer => '${block.name}.json',
  BridgeConfigKind.instruction || BridgeConfigKind.skill => block.name,
};

String serverName(String fileName) => fileName.endsWith('.json')
    ? fileName.substring(0, fileName.length - '.json'.length)
    : fileName;

const _hostOnly = 'host-only:';

String hostOnlyId(CapabilityBlock block) =>
    '$_hostOnly${block.kind.name}:${block.name}';

CapabilityBlock? hostOnlyBlock(String id) {
  if (!id.startsWith(_hostOnly)) return null;
  final rest = id.substring(_hostOnly.length);
  final split = rest.indexOf(':');
  if (split < 0) return null;
  final kind = BridgeConfigKind.values
      .where((kind) => kind.name == rest.substring(0, split))
      .firstOrNull;
  if (kind == null) return null;
  return (kind: kind, name: rest.substring(split + 1));
}

Map<CapabilityBlock, Object> configOf(
  BridgeApplyReport report,
  AreaItems items,
) {
  final ours = {for (final skill in items.liquidSkills) skill.name};
  return {
    for (final entry in report.blocks)
      if (entry.state == BridgeBlockState.differs &&
          !(entry.kind == BridgeConfigKind.skill && ours.contains(entry.name)))
        blockOf(entry): ?hostVersion(entry),
  };
}

bool sameConfig(
  Map<CapabilityBlock, Object> a,
  Map<CapabilityBlock, Object> b,
) =>
    a.length == b.length &&
    a.entries.every((entry) => sameVersion(entry.value, b[entry.key]));

int differenceCount(
  Map<CapabilityBlock, Object> a,
  Map<CapabilityBlock, Object> b,
) => {
  ...a.keys,
  ...b.keys,
}.where((block) => !sameVersion(a[block], b[block])).length;

ConfigCounts countsOf(Map<CapabilityBlock, Object> config) {
  int count(BridgeConfigKind kind) =>
      config.keys.where((block) => block.kind == kind).length;
  return (
    instructions: count(BridgeConfigKind.instruction),
    skills: count(BridgeConfigKind.skill),
    mcpServers: count(BridgeConfigKind.mcpServer),
  );
}

List<String> countParts(ConfigCounts counts) => [
  plural(counts.instructions, 'instruction'),
  plural(counts.skills, 'skill'),
  plural(counts.mcpServers, 'MCP server'),
];

String countsText(ConfigCounts counts) {
  final parts = [
    if (counts.instructions > 0) plural(counts.instructions, 'instruction'),
    if (counts.skills > 0) plural(counts.skills, 'skill'),
    if (counts.mcpServers > 0) plural(counts.mcpServers, 'MCP server'),
  ];
  return parts.isEmpty ? 'nothing' : listed(parts);
}

String listed(List<String> names) => switch (names) {
  [] => '',
  [final only] => only,
  [...final first, final last] => '${first.join(', ')} and $last',
};
