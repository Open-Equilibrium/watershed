import '../format.dart';
import '../rust/api/host_notices.dart';
import '../session/sidebar_settings.dart';

typedef StrainedHost = ({
  String? address,
  String environment,
  String name,
  BridgeHostPressure pressure,
  List<BridgePressureWarning> warnings,
});

enum PressureHideFor { untilClear, hour, tomorrow }

List<BridgePressureWarning> shownWarnings(
  String environment,
  BridgeHostPressure pressure,
  List<PressureHide> hidden,
  int now,
) => [
  for (final warning in pressure.warnings)
    if (!hidden.any(
      (hide) =>
          hide.environment == environment &&
          hide.kind == warning.kind.name &&
          switch (hide.until) {
            final until? => now < until,
            null => hide.since == warning.sinceMs,
          },
    ))
      warning,
];

bool canHideUntilClear(List<StrainedHost> strained) => strained.every(
  (host) => host.warnings.every((warning) => warning.sinceMs != null),
);

List<PressureHide> hidePressure(
  List<PressureHide> hidden,
  List<StrainedHost> strained,
  PressureHideFor choice,
  DateTime now,
) {
  final at = now.millisecondsSinceEpoch;
  final added = [
    for (final host in strained)
      for (final BridgePressureWarning(:kind, :sinceMs) in host.warnings)
        (
          environment: host.environment,
          kind: kind.name,
          since: sinceMs,
          until: switch (choice) {
            PressureHideFor.tomorrow => DateTime(
              now.year,
              now.month,
              now.day + 1,
              9,
            ).millisecondsSinceEpoch,
            PressureHideFor.untilClear when sinceMs != null => null,
            _ => at + Duration.millisecondsPerHour,
          },
        ),
  ];
  return [
    for (final hide in hidden)
      if ((hide.until == null || at < hide.until!) &&
          !added.any(
            (next) =>
                next.environment == hide.environment && next.kind == hide.kind,
          ))
        hide,
    ...added,
  ];
}

String pressureTitle(BridgePressureKind kind, String? name) => switch (kind) {
  BridgePressureKind.memory =>
    name == null ? 'Low on memory' : '$name is low on memory',
  BridgePressureKind.disk =>
    name == null
        ? 'Almost out of disk space'
        : '$name is almost out of disk space',
  BridgePressureKind.io =>
    name == null ? 'Disk I/O waits' : 'Disk I/O waits on $name',
  BridgePressureKind.cpu =>
    name == null ? 'Machine overloaded' : '$name is overloaded',
};

String pressureSummary(List<StrainedHost> strained) {
  final first = strained.first.warnings.first.kind;
  if (strained case [final only]) return pressureTitle(first, only.name);
  final count = strained.length;
  if (strained.any((host) => host.warnings.first.kind != first)) {
    return '$count machines need attention';
  }
  return switch (first) {
    BridgePressureKind.memory => '$count machines are low on memory',
    BridgePressureKind.disk => '$count machines are almost out of disk space',
    BridgePressureKind.io => '$count machines have disk I/O waits',
    BridgePressureKind.cpu => '$count machines are overloaded',
  };
}

String pressureExplanation(
  BridgePressureKind kind,
  BridgeHostPressure? pressure,
) => switch (kind) {
  BridgePressureKind.memory =>
    macMemoryText(pressure) ??
        'Agents keep waiting while the system frees up memory, so they may '
            'stop responding. Stopping the largest agent helps the rest.',
  BridgePressureKind.disk => switch (pressure?.diskFreeBytes) {
    final free? =>
      '${formatBytes(free)} left where T3 Code keeps its data and worktrees. '
          'Agents fail once it is full. Remove worktrees you no longer need.',
    null =>
      'Agents fail once the disk is full. Remove worktrees you no longer '
          'need.',
  },
  BridgePressureKind.cpu => 'Some tasks are waiting for a free CPU.',
  BridgePressureKind.io => 'Some tasks are waiting for disk reads or writes.',
};

String? macMemoryText(BridgeHostPressure? pressure) {
  if (pressure == null || !pressure.macMemory) return null;
  return switch (pressure.macAgentBytes) {
    final used? =>
      'Local agents and their tools use about ${formatBytes(used)}. macOS can '
          'include this in T3 Code’s memory total.',
    null =>
      'macOS can include local agents and their tools in T3 Code’s '
          'memory total.',
  };
}

String pressureUsage(BridgePressureAgent agent, {required bool byCpu}) {
  final cores = byCpu ? agent.cpuCores : null;
  if (cores == null) return formatBytes(agent.memoryBytes);
  final shown = cores == cores.roundToDouble()
      ? cores.toStringAsFixed(0)
      : cores.toStringAsFixed(1);
  return shown == '1' ? '1 core' : '$shown cores';
}

String? culpritNote(BridgeHostPressure? pressure, String thread) {
  if (pressure == null ||
      !pressure.warnings.any(
        (warning) =>
            warning.kind == BridgePressureKind.memory ||
            warning.kind == BridgePressureKind.cpu,
      )) {
    return null;
  }
  final agent = pressure.agents
      .where((agent) => agent.threadId == thread)
      .firstOrNull;
  if (agent == null) return null;
  final byCpu = pressure.byCpu;
  final strain = byCpu ? 'overloaded' : 'low on memory';
  return 'Using ${pressureUsage(agent, byCpu: byCpu)} while this machine is '
      '$strain. Stopping it helps the rest.';
}
