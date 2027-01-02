import 'dart:async';

import 'package:flutter/foundation.dart';

import '../reveal_file.dart';
import '../rust/api/capabilities.dart';
import '../rust/api/hosts.dart';
import '../settings_file.dart';
import '../text.dart';
import '../workspace/workspace_switcher.dart' show shownWorkspace;
import '../workspace/workspaces.dart';
import 'host_capabilities.dart';

export '../text.dart' show messageOf;

@immutable
class const SavedAgentHost({
  required final String name,
  required final String address,
  required final String client,
  final bool active = false,
  final BridgeFollows? follows,
}) {
  static SavedAgentHost? fromJson(Object? json) {
    if (json is! Map<String, Object?>) return null;
    final name = json['name'];
    final address = json['address'];
    final client = json['client'];
    if (name is! String || address is! String || client is! String) {
      return null;
    }
    return SavedAgentHost(
      name: name,
      address: address,
      client: client,
      active: json['active'] == true,
      follows: switch (json['follows']) {
        {'workspace': final String workspace, 'name': final String name} =>
          BridgeFollows(workspace: workspace, name: name),
        _ => null,
      },
    );
  }

  SavedAgentHost copyWith({bool? active, BridgeFollows? follows}) =>
      SavedAgentHost(
        name: name,
        address: address,
        client: client,
        active: active ?? this.active,
        follows: follows ?? this.follows,
      );

  Map<String, Object?> toJson() => {
    'name': name,
    'address': address,
    'client': client,
    'active': active,
    if (follows case final follows?)
      'follows': {'workspace': follows.workspace, 'name': follows.name},
  };
}

typedef UpdateScope = ({String? address});

List<String?> pinnedFirst(Iterable<String?> addresses, Set<String?> pinned) => [
  ...addresses.where(pinned.contains),
  ...addresses.where((address) => !pinned.contains(address)),
];

@immutable
class const AgentHostsSettings([
  final List<SavedAgentHost> hosts = const [],
  final Map<String, String> areas = const {},
  final Set<String?> pinned = const {},
  final bool isolationShown = false,
]) {
  factory AgentHostsSettings.fromJson(Map<String, Object?> json) {
    final hosts = json['hosts'];
    final areas = json['areas'];
    return AgentHostsSettings(
      [
        if (hosts is List)
          for (final host in hosts) ?SavedAgentHost.fromJson(host),
      ],
      {
        if (areas is Map<String, Object?>)
          for (final MapEntry(:key, :value) in areas.entries)
            if (value is String) key: value,
      },
      {
        if (json['pinned'] case final List<Object?> pinned)
          for (final address in pinned)
            if (address is String?) address,
      },
      json['isolationShown'] == true,
    );
  }

  static Future<AgentHostsSettings> load(SettingsFile file) async =>
      .fromJson(await file.load() ?? const {});

  static Future<void> Function(AgentHostsSettings next) savedIn(
    SettingsFile file,
    AgentHostsSettings loaded,
  ) {
    Set<String> listed(AgentHostsSettings settings) => {
      for (final host in settings.hosts) host.address,
    };
    var known = listed(loaded);
    return (next) async {
      final kept = await file.kept();
      final hosts = mergedList(
        next.hosts,
        kept == null
            ? null
            : AgentHostsSettings.fromJson(kept).hosts
                  .map((host) => host.copyWith(active: false)),
        known,
        (host) => host.address,
      );
      await file.save(
        AgentHostsSettings(
          hosts,
          next.areas,
          next.pinned,
          next.isolationShown,
        ).toJson(),
      );
      known = listed(next);
    };
  }

  String? get activeAddress =>
      hosts.where((host) => host.active).firstOrNull?.address;

  AgentHostsSettings added(SavedAgentHost host) => AgentHostsSettings(
    [
      for (final saved in hosts) saved.address == host.address ? host : saved,
      if (!hosts.any((saved) => saved.address == host.address)) host,
    ],
    areas,
    pinned,
    isolationShown,
  );

  AgentHostsSettings without(String address) => AgentHostsSettings(
    [
      for (final host in hosts)
        if (host.address != address) host,
    ],
    areas,
    {...pinned}..remove(address),
    isolationShown,
  );

  AgentHostsSettings withPin(String? address, {required bool pinned}) =>
      AgentHostsSettings(hosts, areas, {
        for (final other in this.pinned)
          if (other != address) other,
        if (pinned) address,
      }, isolationShown);

  AgentHostsSettings withActive(String? address) => AgentHostsSettings(
    [for (final host in hosts) host.copyWith(active: host.address == address)],
    areas,
    pinned,
    isolationShown,
  );

  AgentHostsSettings withFollows(String address, BridgeFollows follows) =>
      AgentHostsSettings(
        [
          for (final host in hosts)
            host.address == address ? host.copyWith(follows: follows) : host,
        ],
        areas,
        pinned,
        isolationShown,
      );

  AgentHostsSettings withArea(String dir, String area) =>
      AgentHostsSettings(hosts, {...areas, dir: area}, pinned, isolationShown);

  Map<String, Object?> toJson() => {
    'hosts': [for (final host in hosts) host.toJson()],
    if (areas.isNotEmpty) 'areas': areas,
    if (pinned.isNotEmpty) 'pinned': [...pinned],
    if (isolationShown) 'isolationShown': true,
  };
}

abstract interface class AgentHostBridge() {
  Future<BridgePairing> pair(String address, String code);

  Future<void> forget(String address);

  Future<BridgeReach> reach(String? address);
}

class RustAgentHostBridge({final String? home}) implements AgentHostBridge {
  @override
  Future<BridgePairing> pair(String address, String code) =>
      pairAgentHost(address: address, code: code);

  @override
  Future<void> forget(String address) => forgetAgentHost(address: address);

  @override
  Future<BridgeReach> reach(String? address) => address == null
      ? reachLocalAgentHost(home: home)
      : reachRemoteAgentHost(address: address);
}

class const AgentHostsError(final String message) implements Exception {
  @override
  String toString() => message;
}

String hostProblem(String? address, Object error) => address == null
    ? messageOf(error)
    : 'Liquid could not connect to the agent host $address: ${messageOf(error)}';

typedef FollowableWorkspaces = ({
  List<BridgeFollows> all,
  BridgeFollows? current,
});

FollowableWorkspaces followable(
  Workspaces workspaces,
  Map<String, String> areas,
) {
  final all = [
    for (final entry in workspaces.entries)
      BridgeFollows(
        workspace: areas[entry.dir] ?? entry.dir,
        name: shownWorkspace(entry.name),
      ),
  ];
  return (all: all, current: all.elementAtOrNull(workspaces.at));
}

@immutable
class const CapabilitiesResult(
  final String text, {
  final bool failed = false,
  final String? message,
  final VoidCallback? retry,
  final VoidCallback? apply,
  final VoidCallback? addSets,
  final VoidCallback? review,
});

abstract interface class AgentHostLinks() {
  Future<void> connect(String? address);

  Listenable get connections;

  bool online(String? address);

  bool pairingRefused(String address);

  String? environmentOf(String? address);

  HostCapabilities host(String? address, [String? environment]);

  void disconnect(String address);

  Future<String?> startOn(String? address);
}

class AgentHostsController({
  required AgentHostsSettings settings,
  required final AgentHostBridge bridge,
  required final Future<void> Function(AgentHostsSettings settings) save,
  required final AgentHostLinks links,
  required final FollowableWorkspaces Function() workspaces,
}) extends ValueNotifier<AgentHostsSettings> {
  this : super(settings) {
    links.connections.addListener(_connectionsChanged);
    _connectionsChanged();
  }

  final capabilitiesResults = ValueNotifier<Map<String?, CapabilitiesResult>>(
    const {},
  );

  BridgeFollows? _thisMacFollows;

  static const again = Duration(seconds: 15);

  final _online = <String?, VoidCallback>{};

  int _followChoices = 0;

  int _choices = 0;

  int _changes = 0;

  Future<void> _pending = Future.value();

  bool get changing => _changes > 0;

  Future<T> _change<T>(Future<T> Function() change) async {
    _changes++;
    notifyListeners();
    try {
      return await change();
    } finally {
      _changes--;
      notifyListeners();
    }
  }

  Future<T> _step<T>(String failed, Future<T> Function() step) async {
    try {
      return await step();
    } on Object catch (error) {
      throw AgentHostsError('$failed ${messageOf(error)}');
    }
  }

  Future<T> _serial<T>(Future<T> Function() work) {
    final run = _pending.then((_) => work());
    _pending = run.then<void>((_) {}, onError: (Object _) {});
    return run;
  }

  Future<void> _write(
    AgentHostsSettings Function(AgentHostsSettings current) change,
  ) => _serial(() async {
    final next = change(value);
    await save(next);
    value = next;
  });

  Future<void> noteIsolation() => _write(
    (current) =>
        AgentHostsSettings(current.hosts, current.areas, current.pinned, true),
  );

  Future<SavedAgentHost> pair(String address, String code) async {
    const failed = 'Could not add the agent host; nothing changed in Liquid.';
    final previous = value.hosts
        .where((host) => host.address == address)
        .firstOrNull;
    if (previous != null && !links.pairingRefused(address)) {
      throw AgentHostsError('$failed ${previous.name} is already listed.');
    }
    final paired = await _step(failed, () => bridge.pair(address, code));
    final host = SavedAgentHost(
      name: paired.host,
      address: address,
      client: paired.client,
      active: previous?.active ?? false,
      follows: previous?.follows ?? workspaces().current,
    );
    var registered = false;
    try {
      await _write((current) => current.added(host));
      registered = true;
      await links.connect(address);
      if (_sameHostAs(address) case final listed?) {
        throw AgentHostsError('It is the same agent host as $listed.');
      }
    } on Object catch (error) {
      final kept =
          '${paired.host} keeps this device paired as ${paired.client}; run meta host revoke ${paired.client} there to remove it.';
      if (previous != null) {
        throw AgentHostsError(
          'Could not finish pairing ${previous.name}. $kept ${messageOf(error)}',
        );
      }
      if (registered) {
        try {
          await _write((current) => current.without(address));
          links.disconnect(address);
        } on Object catch (removing) {
          throw AgentHostsError(
            'Could not add the agent host. $kept ${messageOf(error)} It stays in the list, because ${messageOf(removing)}',
          );
        }
      }
      try {
        await bridge.forget(address);
      } on Object catch (forgetting) {
        throw AgentHostsError(
          'Could not add the agent host. $kept Its device token could not be forgotten, so the $keyStoreName still holds it. ${messageOf(forgetting)}',
        );
      }
      throw AgentHostsError(
        'Could not add the agent host. $kept ${messageOf(error)}',
      );
    }
    try {
      await refreshFollows(address);
    } on Object catch (_) {}
    return value.hosts.firstWhere((saved) => saved.address == address);
  }

  String? _sameHostAs(String address) {
    final environment = links.environmentOf(address);
    if (environment == null) return null;
    for (final other in addresses) {
      if (other != address && links.environmentOf(other) == environment) {
        return _nameOf(other, value);
      }
    }
    return null;
  }

  List<String?> get addresses => [
    null,
    for (final host in value.hosts) host.address,
  ];

  void _connectionsChanged() {
    for (final address in addresses) {
      if (!links.online(address)) {
        _online.remove(address)?.call();
      } else if (!_online.containsKey(address)) {
        _learnFollows(address);
      }
    }
  }

  void _learnFollows(String? address) {
    Timer? retry;
    void cancel() => retry?.cancel();
    _online[address] = cancel;
    var delay = again;
    Future<void> learn() async {
      try {
        await refreshFollows(address);
      } on Object {
        if (_online[address] != cancel) return;
        retry = Timer(delay, learn);
        if (delay < again * 8) delay *= 2;
      }
    }

    unawaited(learn());
  }

  Future<void> pin(String? address, {required bool pinned}) =>
      _write((current) => current.withPin(address, pinned: pinned));

  Future<void> rememberArea(String dir, String area) async {
    if (value.areas[dir] == area) return;
    await _write((current) => current.withArea(dir, area));
  }

  BridgeFollows? followsOf(String? address) => address == null
      ? _thisMacFollows
      : value.hosts
            .where((host) => host.address == address)
            .firstOrNull
            ?.follows;

  Future<void> refreshFollows(String? address) async {
    final choices = _followChoices;
    final environment = links.environmentOf(address);
    final reported = await links
        .host(address, environment)
        .capabilitiesFollows();
    if (choices != _followChoices) return;
    if (reported != null) return _remember(address, reported);
    final fallback = followsOf(address) ?? workspaces().current;
    if (fallback == null) return;
    await links.host(address, environment).capabilitiesFollow(fallback);
    await _remember(address, fallback);
  }

  Future<void> follow(
    String? address,
    BridgeFollows follows, {
    String? environment,
  }) => _change(() async {
    _followChoices++;
    final name = _nameOf(address, value);
    await _step(
      'Could not make $name follow ${follows.name}; nothing changed.',
      () => links.host(address, environment).capabilitiesFollow(follows),
    );
    await _step(
      '$name follows ${follows.name} now, but this device could not keep that.',
      () => _remember(address, follows),
    );
  });

  Future<void> _remember(String? address, BridgeFollows follows) async {
    if (followsOf(address) == follows) return;
    if (address == null) {
      _thisMacFollows = follows;
      notifyListeners();
      return;
    }
    await _write((current) => current.withFollows(address, follows));
  }

  @override
  void dispose() {
    for (final cancel in _online.values) {
      cancel();
    }
    _online.clear();
    links.connections.removeListener(_connectionsChanged);
    capabilitiesResults.dispose();
    super.dispose();
  }

  Future<void> remove(SavedAgentHost host) => _change(() async {
    await _step(
      'Could not remove ${host.name}; nothing changed.',
      () => bridge.forget(host.address),
    );
    await _step(
      'Could not remove ${host.name} from the list; its token here is forgotten, so remove it again to finish.',
      () => _write((current) => current.without(host.address)),
    );
    _online.remove(host.address)?.call();
    links.disconnect(host.address);
    if (!host.active) return;
    final choice = ++_choices;
    final failure = await links.startOn(null);
    if (failure != null && choice == _choices) {
      throw AgentHostsError(
        'Removed ${host.name} from this device, but new threads could not start on $thisMacName. $failure',
      );
    }
  });

  Future<void> use(String? address) => _change(() async {
    final choice = ++_choices;
    final previous = value;
    final failed =
        'Could not use ${_nameOf(address, previous)} for threads; nothing changed.';
    await _step(failed, () => _write((current) => current.withActive(address)));
    if (choice != _choices) return;
    final failure = await links.startOn(address);
    if (failure == null || choice != _choices) return;
    try {
      await _write((current) => current.withActive(previous.activeAddress));
    } on Object catch (error) {
      throw AgentHostsError(
        'Could not use ${_nameOf(address, previous)} for threads, and the saved choice could not be restored, so the next start uses ${_nameOf(address, previous)}. ${messageOf(error)}',
      );
    }
    throw AgentHostsError('$failed $failure');
  });

  Future<BridgeReach> reach(String? address) =>
      links.online(address) ? Future.value(.connected) : bridge.reach(address);

  static String _nameOf(String? address, AgentHostsSettings settings) =>
      address == null
      ? thisMacName
      : settings.hosts.firstWhere((host) => host.address == address).name;
}
