import 'dart:collection';
import 'dart:convert';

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
class const AreaItem(
  final String id,
  final CapabilityBlock block,
  final String name, {
  final Map<String, String> files = const {},
  final Set<String> code = const {},
});

@immutable
class const AreaItems({
  required final String area,
  required final List<AreaItem> items,
  final List<BridgeSkill> liquidSkills = const [],
  final bool started = false,
}) {
  bool get undecided => items.isEmpty && !started;
}

sealed class const ItemOnHost();

class const Waiting({
  final DateTime? since,
  final bool offline = false,
  final bool asks = false,
}) extends ItemOnHost;

class const Failed(final String message) extends ItemOnHost;

class const Differs(final BridgeBlockReport report) extends ItemOnHost;

typedef HostState = ({String? address, String name, ItemOnHost state});

@immutable
class const HostResult(final List<HostState> states, final int following) {
  List<HostState> _of<T extends ItemOnHost>() => [
    for (final state in states)
      if (state.state is T) state,
  ];

  List<HostState> get failed => _of<Failed>();

  List<HostState> get differs => _of<Differs>();

  List<HostState> get waiting => _of<Waiting>();
}

@immutable
class const HostQuestion({
  required final String? address,
  required final String name,
  required final Object host,
  required final List<BridgeBlockReport> found,
  required final Map<CapabilityBlock, Object> ours,
  required final Set<CapabilityBlock> newer,
  required final int revision,
  required final List<String> others,
  final bool offline = false,
  final ({DateTime from, DateTime to})? away,
});

typedef HostFailure = ({
  bool placing,
  String? address,
  String name,
  DateTime at,
  String message,
});

String changedOutside(List<HostQuestion> asked) {
  final names = listed([for (final question in asked) question.name]);
  if (asked.length > 1) {
    return '$names were changed outside Liquid. They keep their versions '
        'until you decide.';
  }
  final counts = countsOf({
    for (final report in asked.single.found) blockOf(report): '',
  });
  return '$names was changed outside Liquid: ${listed(countParts(counts))}. '
      'It keeps its versions until you decide.';
}

typedef ChangedFile = ({String name, String ours, String theirs});

List<ChangedFile> changedFiles(
  CapabilityBlock block,
  Object? ours,
  Object? theirs,
) {
  Map<String, String> files(Object? version) => switch (version) {
    final Map<String, String> files => files,
    final String text => {shownName(block): text},
    _ => const {},
  };
  final (before, after) = (files(ours), files(theirs));
  return [
    for (final name in {...before.keys, ...after.keys})
      if (before[name] != after[name])
        (name: name, ours: before[name] ?? '', theirs: after[name] ?? ''),
  ];
}

String wentOffline(String host) =>
    '$host went offline. Liquid asks again when it is back.';

String changedAgain(String host) =>
    '$host changed again since you opened this page. Nothing was replaced. '
    'Look at the new version and decide again.';

enum FootKind() {
  none,
  offline,
  asks,
  failed,
}

@immutable
class const FootRow({
  required final String? address,
  required final String name,
  required final String text,
  required final FootKind kind,
});

typedef ConfigCounts = ({int instructions, int skills, int mcpServers});

@immutable
class const FirstOpenHost({
  required final String? address,
  required final String name,
  required final bool threads,
  required final bool primary,
  final ConfigCounts? counts,
  final int? differs,
  final String? differsFrom,
  final DateTime? offlineSince,
  final String? setsWarning,
  final Future<void> Function()? takeOver,
}) {
  String get summary {
    if (offlineSince case final since?) {
      return 'Offline since ${formatClock(since)} · compared when it is back';
    }
    return [
      if (threads) 'Used for threads',
      if (counts case final counts?) ...countParts(counts, all: true),
      if (differs case final differs? when differs > 0)
        'differs from $differsFrom in $differs',
    ].join(' · ');
  }
}

@immutable
class const FirstOpen({
  required final String area,
  required final List<String> followers,
  required final List<FirstOpenHost> hosts,
  final Future<void> Function()? startEmpty,
}) {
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
    ...countParts(counts),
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
    (kind: .instruction, name: item.name): item.text,
  for (final skill in capabilities.skills)
    (kind: .skill, name: skill.name): {
      for (final file in skill.files) file.name: file.text,
    },
  for (final item in capabilities.mcpServers)
    (kind: .mcpServer, name: item.name): item.text,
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
    instructions: texts(.instruction),
    skills: [
      for (final MapEntry(:key, :value) in versions.entries)
        if (key.kind == .skill && value is Map<String, String>)
          BridgeSkill(
            name: key.name,
            files: [
              for (final file in value.entries)
                BridgeCapabilityText(name: file.key, text: file.value),
            ],
          ),
    ],
    mcpServers: texts(.mcpServer),
    sets: sets,
    sent: sent,
  );
}

BridgeBlockReport differing(CapabilityBlock block, Object? version) =>
    BridgeBlockReport(
      kind: block.kind,
      name: block.name,
      state: .differs,
      hostText: version is String ? version : null,
      hostFiles: version is Map<String, String>
          ? [
              for (final MapEntry(:key, :value) in version.entries)
                BridgeCapabilityText(name: key, text: value),
            ]
          : null,
    );

String setsText(BridgeHostSets? sets) => [
  sets?.defaultSet,
  for (final set in sets?.sets ?? const <BridgeHostSet>[]) ...[
    (set.id, set.name),
    set.skills,
    set.servers,
  ],
].toString();

Object? hostVersion(BridgeBlockReport report) => report.kind == .skill
    ? switch (report.hostFiles) {
        final files? => {for (final file in files) file.name: file.text},
        null => null,
      }
    : report.hostText;

List<String> deletedValues(BridgeBlockReport report) => [
  ...?report.deletes?.env,
  ...?report.deletes?.headers,
];

bool sameReport(BridgeBlockReport a, BridgeBlockReport b) =>
    sameVersion(hostVersion(a), hostVersion(b)) &&
    listEquals(deletedValues(a), deletedValues(b));

bool storedVersion(CapabilityBlock block, Object? stored, Object? sent) {
  if (sameVersion(stored, sent)) return true;
  if (block.kind != .mcpServer || stored is! String || sent is! String) {
    return false;
  }
  String canonical(String text) => jsonEncode(
    jsonDecode(
      text,
      reviver: (key, value) {
        if (value is! Map<String, Object?>) return value;
        if (key == null) {
          value.removeWhere(
            (key, value) =>
                value == null ||
                key == 'args' && value is List && value.isEmpty ||
                (key == 'env' || key == 'headers') &&
                    value is Map &&
                    value.isEmpty,
          );
        }
        return SplayTreeMap<String, Object?>.of(value);
      },
    ),
  );
  try {
    return canonical(stored) == canonical(sent);
  } on FormatException {
    return false;
  }
}

bool sameVersion(Object? a, Object? b) => switch ((a, b)) {
  (final Map<String, String> a, final Map<String, String> b) => mapEquals(a, b),
  _ => a == b,
};

String shownName(CapabilityBlock block) => switch (block.kind) {
  .mcpServer => '${block.name}.json',
  .instruction || .skill => block.name,
};

String serverName(String fileName) => fileName.endsWith('.json')
    ? fileName.substring(0, fileName.length - '.json'.length)
    : fileName;

Map<CapabilityBlock, Object> configOf(
  BridgeApplyReport report,
  AreaItems items,
) {
  final ours = {for (final skill in items.liquidSkills) skill.name};
  return {
    for (final entry in report.blocks)
      if (entry.state == .differs &&
          !(entry.kind == .skill && ours.contains(entry.name)))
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
    instructions: count(.instruction),
    skills: count(.skill),
    mcpServers: count(.mcpServer),
  );
}

List<String> countParts(ConfigCounts counts, {bool all = false}) => [
  for (final (count, name) in [
    (counts.instructions, 'instruction'),
    (counts.skills, 'skill'),
    (counts.mcpServers, 'MCP server'),
  ])
    if (all || count > 0) plural(count, name),
];

String listed(List<String> names) => switch (names) {
  [] => '',
  [final only] => only,
  [...final first, final last] => '${first.join(', ')} and $last',
};
