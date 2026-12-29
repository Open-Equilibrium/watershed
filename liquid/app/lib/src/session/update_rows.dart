import '../rust/third_party/meta_harness_core.dart';

typedef HostUpdates = Map<String?, List<ProviderUpdate>>;

typedef UpdateKey = ({
  String? address,
  String instance,
  UpdateState state,
  int? at,
});

typedef UpdateRow = ({String? address, List<ProviderUpdate> shown});

enum const UpdateStage(final String word) {
  offline('Not connected'),
  updating('Updating'),
  failed('Failed'),
  left('Not updated'),
  offered('Update available'),
  updated('Updated'),
  none('Nothing to update'),
}

typedef UpdateStatus = ({UpdateStage stage, ProviderUpdate update, bool open});

typedef LiveUpdate = ({UpdateRow row, UpdateStatus status});

UpdateKey updateKey(String? address, ProviderUpdate update) => (
  address: address,
  instance: update.instance,
  state: update.state,
  at: update.finishedMs,
);

bool updateActive(ProviderUpdate update) =>
    update.state == .queued || update.state == .running;

bool updateOffered(ProviderUpdate update) =>
    update.canUpdate && !updateActive(update);

bool updateEnded(ProviderUpdate update) => switch (update.state) {
  .succeeded || .failed || .unchanged => true,
  _ => false,
};

bool isDefault(ProviderUpdate update) => update.instance == update.driver;

Iterable<(ProviderUpdate shown, ProviderUpdate now)> _pairs(
  UpdateRow row,
  List<ProviderUpdate> reported,
) sync* {
  for (final shown in row.shown) {
    for (final now in reported) {
      if (now.instance == shown.instance) yield (shown, now);
    }
  }
}

UpdateStatus updateStatus(
  UpdateRow row,
  List<ProviderUpdate>? reported, {
  required Set<UpdateKey> settled,
  bool asked = false,
}) {
  if (reported == null) {
    return (stage: .offline, update: row.shown.first, open: false);
  }
  final pairs = [..._pairs(row, reported)];
  bool news(ProviderUpdate now) =>
      !settled.contains(updateKey(row.address, now));
  bool moved(ProviderUpdate shown, ProviderUpdate now) =>
      now.version != null && now.version != shown.version;
  bool succeeded(ProviderUpdate now) => now.state == .succeeded && news(now);
  UpdateStatus? first(
    UpdateStage stage,
    bool Function(ProviderUpdate shown, ProviderUpdate now) test, {
    bool open = true,
  }) {
    for (final (shown, now) in pairs) {
      if (test(shown, now)) {
        return (stage: stage, update: now, open: open && updateOffered(now));
      }
    }
    return null;
  }

  return first(.updating, (_, now) => updateActive(now)) ??
      first(
        .failed,
        (_, now) =>
            (now.state == .failed || now.state == .unchanged) && news(now),
      ) ??
      first(
        asked ? .left : .offered,
        (shown, now) =>
            updateOffered(now) &&
            !moved(shown, now) &&
            (asked || !succeeded(now)),
      ) ??
      first(
        .updated,
        (shown, now) => moved(shown, now) || succeeded(now),
        open: !asked,
      ) ??
      (stage: .none, update: row.shown.first, open: false);
}

List<LiveUpdate> liveUpdates(HostUpdates hosts, Set<UpdateKey> settled) => [
  for (final MapEntry(key: address, value: reported) in hosts.entries)
    for (final shown in _grouped(reported))
      if ((address: address, shown: shown) case final row)
        (row: row, status: updateStatus(row, reported, settled: settled)),
];

Iterable<List<ProviderUpdate>> _grouped(List<ProviderUpdate> updates) {
  final groups = <(String, String?, String?), List<ProviderUpdate>>{};
  for (final update in updates) {
    final group = groups[(update.driver, update.version, update.latest)] ??= [];
    isDefault(update) ? group.insert(0, update) : group.add(update);
  }
  return groups.values;
}

Map<String?, int> offeredCounts(HostUpdates hosts) {
  final counts = <String?, int>{};
  for (final (:row, :status) in liveUpdates(hosts, const {})) {
    if (!status.open) continue;
    counts.update(row.address, (count) => count + 1, ifAbsent: () => 1);
  }
  return counts;
}

String? instanceToAsk(UpdateRow row, List<ProviderUpdate> reported) {
  final pairs = [..._pairs(row, reported)];
  if (pairs.any((pair) => updateActive(pair.$2))) return null;
  for (final (shown, now) in pairs) {
    if (updateOffered(now) &&
        shown.version == now.version &&
        shown.latest == now.latest) {
      return now.instance;
    }
  }
  return null;
}

UpdateRow asReported(UpdateRow row, List<ProviderUpdate> reported) => (
  address: row.address,
  shown: [
    for (final shown in row.shown)
      reported.where((now) => now.instance == shown.instance).firstOrNull ??
          shown,
  ],
);

String versionStep(ProviderUpdate update) => switch (update) {
  ProviderUpdate(:final name, :final version?, :final latest?) =>
    '$name $version → $latest',
  ProviderUpdate(:final name, :final latest?) => '$name $latest',
  ProviderUpdate(:final name) => '$name to the latest version',
};

String updateTitle(UpdateStatus status) {
  final ProviderUpdate(:name, :version, :latest) = status.update;
  return [
    name,
    ?switch (status.stage) {
      .offline || .updating || .failed => latest,
      .left || .offered || .updated => version,
      .none => null,
    },
  ].join(' ');
}

String? updateDetail(UpdateRow row, UpdateStatus status) {
  final (:stage, :update, open: _) = status;
  return switch (stage) {
    .updating => update.message ?? (update.state == .queued ? 'Waiting' : null),
    .failed =>
      update.message ??
          (update.state == .failed
              ? 'The update failed.'
              : 'It still appears outdated after the update.'),
    .left => switch (update.latest) {
      final latest? when latest != row.shown.first.latest =>
        'Not updated: $latest is available now',
      _ => 'Not updated',
    },
    .none => UpdateStage.none.word,
    .offline || .offered || .updated => null,
  };
}

UpdateStage hostStage(Iterable<UpdateStage> stages) =>
    .values.firstWhere(stages.contains);
