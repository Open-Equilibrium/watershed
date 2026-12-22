import 'package:flutter/foundation.dart';

import '../format.dart';
import '../rust/api/capabilities.dart';
import '../rust/api/capability_sets.dart';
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
    this.started = false,
  });

  final String area;
  final List<AreaItem> items;
  final List<BridgeSkill> liquidSkills;
  final bool started;

  bool get undecided => items.isEmpty && !started;
}

sealed class ItemOnHost {
  const ItemOnHost();
}

class Waiting extends ItemOnHost {
  const Waiting({this.since, this.offline = false, this.asks = false});

  final DateTime? since;
  final bool offline;
  final bool asks;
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

enum FootKind { none, offline, asks, failed }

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
    this.setsWarning,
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
  final String? setsWarning;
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
    this.startEmpty,
  });

  final String area;
  final List<String> followers;
  final List<FirstOpenHost> hosts;
  final Future<void> Function()? startEmpty;

  bool get differ => hosts.any((host) => (host.differs ?? 0) > 0);
}

String _lose(int? count) =>
    'threads and agents that use ${count == 1 ? 'it' : 'one'} lose its tools '
    'until you give them a set again.';

String setsWarning(String host, int? count) => [
  if (count == null)
    'Liquid could not read whether $host has capability sets. They are'
  else
    '${plural(count, 'capability set')} of $host ${count == 1 ? 'is' : 'are'}',
  'not taken over. T${_lose(count).substring(1)}',
].join(' ');

String setsMissing(String host, int count) =>
    '${plural(count, 'capability set')} of $host ${count == 1 ? 'is' : 'are'} '
    'not in this Workspace. If you apply without adding '
    '${count == 1 ? 'it' : 'them'}, ${_lose(count)}';

String setsOnlyFrom(String host, int count) =>
    '${plural(count, 'capability set')} of $host ${count == 1 ? 'is' : 'are'} '
    'taken over only from $host. Otherwise ${_lose(count)}';

String takenText(
  Map<CapabilityBlock, Object> config,
  BridgeHostSets? sets,
  List<BridgeSetLeft> left,
) {
  final counts = countsOf(config);
  final refused = left.where((left) => left.entry == null).length;
  final taken = (sets?.sets.length ?? 0) - refused;
  final parts = [
    if (counts.instructions > 0) plural(counts.instructions, 'instruction'),
    if (counts.skills > 0) plural(counts.skills, 'skill'),
    if (counts.mcpServers > 0) plural(counts.mcpServers, 'MCP server'),
    if (taken > 0) plural(taken, 'capability set'),
  ];
  return parts.isEmpty ? 'nothing' : listed(parts);
}

List<String> leftText(List<BridgeSetLeft> left, String host) {
  final entries = [
    for (final BridgeSetLeft(:name, :entry) in left)
      if (entry != null) '$entry ($name)',
  ];
  final sets = [
    for (final BridgeSetLeft(:name, :entry) in left)
      if (entry == null) name,
  ];
  final it = entries.length == 1 ? 'it' : 'them';
  return [
    if (entries.isNotEmpty)
      'Left out of the sets, as $host does not have $it: ${listed(entries)}.',
    if (sets.isNotEmpty)
      'The capability ${sets.length == 1 ? 'set' : 'sets'} ${listed(sets)} '
          '${sets.length == 1 ? 'was' : 'were'} not taken over.',
  ];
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
  BridgeSent? sent,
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
    sent: sent,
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

String listed(List<String> names) => switch (names) {
  [] => '',
  [final only] => only,
  [...final first, final last] => '${first.join(', ')} and $last',
};
