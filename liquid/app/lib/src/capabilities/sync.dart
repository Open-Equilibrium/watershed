import 'dart:async';
import 'dart:math';

import 'package:flutter/foundation.dart';

import '../agent_hosts/agent_hosts.dart';
import '../format.dart';
import '../rust/api/capabilities.dart';
import '../rust/api/capabilities_area.dart';
import '../rust/api/capability_sets.dart';
import '../rust/api/handoff.dart';
import '../rust/api/replica.dart';
import '../rust/api/thread_tools.dart';
import 'check.dart';
import 'sync_report.dart';
import '../text.dart';

export 'sync_report.dart';

const answerWithin = Duration(seconds: 10);
const _settle = Duration(milliseconds: 500);

typedef ForHost = ({Set<CapabilityBlock> leave, BridgeSent sent});

typedef _Seen = ({BridgeBlockReport report, String? id, bool replace});

abstract interface class CapabilitiesModel() {
  Future<AreaItems> items({bool fresh = false});

  Future<BridgeCapabilities> export();

  Future<List<BridgeCodeReview>> codeReviews();

  Future<void> takeOver(
    String host,
    BridgeCapabilities shown,
    List<BridgeBlockReport> found,
  );

  Future<bool> untouched();

  Future<ForHost> forHost({
    required Set<CapabilityBlock> held,
    required BridgeSent? sent,
    required BridgeSent sending,
    required Set<CapabilityBlock> overwritten,
  });

  Future<Set<String>> unknownSets(Set<String> ids);

  Future<BridgeTakenOver> import(String host, BridgeCapabilities desired);

  Future<BridgeTakenOver> addSets(String host, BridgeCapabilities desired);

  Future<void> startEmpty();
}

AreaItems areaItemsOf(BridgeCapabilityTree tree) => AreaItems(
  area: tree.area,
  items: [
    for (final entry in tree.instructions)
      AreaItem(entry.id, (kind: .instruction, name: entry.name), entry.name),
    for (final skill in tree.skills)
      AreaItem(
        skill.id,
        (kind: .skill, name: skill.name),
        skill.name,
        files: {for (final file in skill.files) file.id: file.name},
        code: {
          for (final file in skill.files)
            if (file.kind == .skillCode) file.id,
        },
      ),
    for (final entry in tree.mcpServers)
      AreaItem(
        entry.id,
        (kind: .mcpServer, name: serverName(entry.name)),
        entry.name,
        code: {entry.id},
      ),
  ],
  liquidSkills: tree.liquidSkills,
  started: tree.started,
);

List<BridgeBlock> _blocks(Set<CapabilityBlock> blocks) => [
  for (final block in blocks) BridgeBlock(kind: block.kind, name: block.name),
];

class const LiquidCapabilities(
  final LiquidWorkspace workspace, {
  final BridgeCapabilityTree? Function()? tree,
}) implements CapabilitiesModel {
  @override
  Future<AreaItems> items({bool fresh = false}) async => areaItemsOf(
    (fresh ? null : tree?.call()) ?? await workspace.capabilities(),
  );

  @override
  Future<BridgeCapabilities> export() => workspace.capabilitiesExport();

  @override
  Future<List<BridgeCodeReview>> codeReviews() =>
      workspace.capabilitiesCodeReviews();

  @override
  Future<void> takeOver(
    String host,
    BridgeCapabilities shown,
    List<BridgeBlockReport> found,
  ) => workspace.capabilitiesTakeOver(host: host, shown: shown, found: found);

  @override
  Future<bool> untouched() => workspace.capabilitiesUntouched();

  @override
  Future<ForHost> forHost({
    required Set<CapabilityBlock> held,
    required BridgeSent? sent,
    required BridgeSent sending,
    required Set<CapabilityBlock> overwritten,
  }) async {
    final plan = await workspace.capabilitiesForHost(
      held: _blocks(held),
      sent: sent,
      sending: sending,
      overwritten: _blocks(overwritten),
    );
    return (
      leave: {
        for (final block in plan.leave) (kind: block.kind, name: block.name),
      },
      sent: plan.sent,
    );
  }

  @override
  Future<Set<String>> unknownSets(Set<String> ids) async =>
      (await workspace.capabilitiesUnknownSets(setIds: [...ids])).toSet();

  @override
  Future<BridgeTakenOver> import(String host, BridgeCapabilities desired) =>
      workspace.capabilitiesImport(host: host, desired: desired);

  @override
  Future<BridgeTakenOver> addSets(String host, BridgeCapabilities desired) =>
      workspace.capabilitiesAddSets(host: host, desired: desired);

  @override
  Future<void> startEmpty() => workspace.capabilitiesStartEmpty();
}

class _Host(var String? environment) {
  Map<CapabilityBlock, Object>? known;
  Map<CapabilityBlock, Object>? assumed;
  String? sets;
  final reports = <CapabilityBlock, BridgeBlockReport>{};
  final seen = <CapabilityBlock, _Seen>{};
  Set<CapabilityBlock> newer = const {};
  int revision = 0;
  String? failure;
  String? refusal;
  DateTime? failedAt;
  DateTime? appliedAt;
  DateTime? offlineSince;
  ({DateTime from, DateTime to})? away;
  DateTime? sentAt;
  bool late = false;
  Future<void>? run;
  bool adding = false;
  bool again = false;
  Timer? answer;
  bool placing = false;
  List<BridgeValueKeys> values = const [];
  Set<String> lost = const {};
  Set<String> accepted = const {};
  Set<String>? brought;

  bool get asks => brought == null && !accepted.containsAll(lost);

  void leave() {
    if (placing) answer?.cancel();
    placing = false;
    known = null;
    reports.clear();
    seen.clear();
    lost = const {};
    accepted = const {};
    brought = null;
  }

  Map<CapabilityBlock, Object>? get base => known ?? assumed;
}

class CapabilitiesSync({
  required final AgentHostsController hosts,
  required final CapabilitiesModel model,
  required final String folder,
  required final void Function(Object error) failed,
  final CodeChecks? checks,
  final void Function(String text)? notice,
  final VoidCallback? review,
  DateTime Function()? clock,
}) extends ChangeNotifier {
  this : _clock = clock ?? DateTime.now {
    hosts.addListener(_hostsChanged);
    hosts.links.connections.addListener(_hostsChanged);
    checks?.addListener(edited);
  }

  final DateTime Function() _clock;

  AreaItems? _items;
  Map<CapabilityBlock, Object> _desired = const {};
  Map<CapabilityBlock, String?> _ids = const {};
  BridgeHostSets? _sets;
  final _hosts = <String?, _Host>{};
  Map<String?, _Host> _compared = const {};
  Set<String>? _unkept;
  Timer? _edit;
  Future<void>? _reading;
  bool _readAgain = false;
  bool _fresh = false;
  FirstOpen? _firstOpen;
  bool _undecided = false;
  bool _checking = false;
  bool _recheck = false;
  bool _disposed = false;

  _Host _hostAt(String? address) {
    final environment = hosts.links.environmentOf(address);
    final known = _hosts[address];
    if (known != null &&
        (environment == null || environment == known.environment)) {
      return known;
    }
    if (known != null && known.environment == null) {
      return known..environment = environment;
    }
    known?.answer?.cancel();
    return _hosts[address] = _Host(environment);
  }

  AreaItems? get items => _items;

  FirstOpen? get firstOpen => _firstOpen;

  Map<CapabilityBlock, Object> get desired => _desired;

  String? itemOf(CapabilityBlock block) =>
      _items?.items.where((item) => item.block == block).firstOrNull?.id;

  bool _stands(CapabilityBlock block, _Seen seen) =>
      seen.replace || seen.id == itemOf(block);

  BridgeFollows? get _follows => switch (_items) {
    final items? => BridgeFollows(
      workspace: items.area,
      name: hosts.workspaces().current?.name ?? '',
    ),
    null => null,
  };

  String nameOf(String? address) => address == null
      ? thisMacName
      : hosts.value.hosts
                .where((host) => host.address == address)
                .firstOrNull
                ?.name ??
            address;

  bool _followingFolder(String? address) =>
      hosts.followsOf(address)?.workspace == folder;

  bool following(String? address) {
    final followed = hosts.followsOf(address)?.workspace;
    return followed != null && (followed == _items?.area || followed == folder);
  }

  List<String?> get followers => [
    for (final address in hosts.addresses)
      if (following(address)) address,
  ];

  bool online(String? address) => hosts.links.online(address);

  bool _stillHere(String? address, _Host host) =>
      online(address) && following(address) && identical(_hosts[address], host);

  List<BridgeValueKeys>? valuesOn(String? address) => switch (_hosts[address]) {
    final host? when host.known != null => host.values,
    _ => null,
  };

  DateTime? appliedOn(String? address) => _hosts[address]?.appliedAt;

  Future<void> start() async {
    await _read();
    await _round();
  }

  void edited() {
    _edit?.cancel();
    _edit = Timer(_settle, () => unawaited(_editSettled().catchError(failed)));
  }

  Future<void> _editSettled() async {
    await _read();
    await _round();
  }

  Future<void> retry([String? address]) async {
    if (address == null || _items?.undecided != false) return _round();
    await _apply(address);
  }

  Future<void> _read({bool fresh = false}) {
    _fresh |= fresh;
    if (_reading case final reading?) {
      _readAgain = true;
      return reading;
    }
    return _reading = _readUntilCurrent().whenComplete(() => _reading = null);
  }

  Future<void> _readUntilCurrent() async {
    do {
      _readAgain = false;
      await _readOnce();
    } while (_readAgain && !_disposed);
  }

  Future<void> _readOnce() async {
    final fresh = _fresh;
    _fresh = false;
    final items = await model.items(fresh: fresh);
    final export = await model.export();
    final desired = items.items.isEmpty
        ? _liquidOnly(items)
        : versionsOf(export);
    Set<String>? unkept;
    try {
      unkept = {for (final review in await model.codeReviews()) review.code};
    } on Object {
      unkept = null;
    }
    if (_disposed) return;
    final first = _items == null;
    final undone =
        !_idsOf(export.sets).containsAll(_idsOf(_sets)) ||
        items.undecided && _items?.undecided == false;
    if (undone) {
      for (final host in _hosts.values) {
        host.accepted = const {};
      }
    }
    _items = items;
    _desired = desired;
    _ids = {
      for (final entry in export.sent?.blocks ?? const <BridgeSentBlock>[])
        (kind: entry.block.kind, name: entry.block.name): entry.id,
    };
    _sets = export.sets;
    _unkept = unkept;
    for (final host in _hosts.values) {
      host.seen.removeWhere((block, seen) => !_stands(block, seen));
    }
    if (!items.undecided) {
      _undecided = false;
      _setFirstOpen(null);
    }
    checks?.checkAll(_codeFiles(items));
    unawaited(hosts.rememberArea(folder, items.area).catchError((Object _) {}));
    if (first) {
      for (final address in hosts.addresses) {
        final host = _hostAt(address);
        if (!online(address)) host.offlineSince ??= _clock();
        if (host.known == null) host.assumed ??= {...desired};
        host.sets ??= setsText(export.sets);
      }
    }
    notifyListeners();
    _publish();
  }

  List<CodeFile> _codeFiles(AreaItems items) => [
    for (final item in items.items)
      for (final id in item.code)
        if (switch (_desired[item.block]) {
              final String text => text,
              final Map<String, String> files => files[item.files[id]],
              _ => null,
            }
            case final text?)
          (
            item: id,
            file: (item.files[id] ?? item.name).split('/').last,
            text: text,
            mcpServer: item.block.kind == .mcpServer,
          ),
  ];

  Map<CapabilityBlock, Object> _liquidOnly(AreaItems items) => versionsOf(
    BridgeCapabilities(
      instructions: const [],
      skills: items.liquidSkills,
      mcpServers: const [],
    ),
  );

  Future<void> _round() async {
    if (_items == null) return;
    if (_items!.undecided) return _checkFirstOpen();
    await Future.wait([for (final address in followers) _apply(address)]);
  }

  void _hostsChanged() {
    if (_disposed || _items == null) return;
    checks?.checkAll(_codeFiles(_items!), retryUnchecked: true);
    var changed = false;
    final addresses = hosts.addresses;
    _hosts.removeWhere((address, host) {
      if (addresses.contains(address)) return false;
      host.answer?.cancel();
      return true;
    });
    for (final address in addresses) {
      final before = _hosts[address];
      final host = _hostAt(address);
      changed |= before != null && !identical(before, host);
      final up = online(address);
      if (!following(address)) host.leave();
      if (!up && host.offlineSince == null) {
        host
          ..offlineSince = _clock()
          ..brought = null;
        changed = true;
      } else if (up && host.offlineSince != null) {
        host
          ..away = (from: host.offlineSince!, to: _clock())
          ..offlineSince = null;
        changed = true;
        if (following(address)) {
          if (_items!.undecided) {
            unawaited(_checkFirstOpen().catchError(failed));
          } else {
            unawaited(_apply(address));
          }
        }
      } else if (up && following(address) && host.known == null) {
        if (!_items!.undecided && host.run == null) {
          unawaited(_apply(address));
        } else if (_items!.undecided) {
          unawaited(_checkFirstOpen().catchError(failed));
        }
      }
    }
    if ((_firstOpen != null || _checking) &&
        _items!.undecided &&
        _compared.entries.any((at) => !_stillHere(at.key, at.value))) {
      unawaited(_checkFirstOpen().catchError(failed));
    }
    if (changed) {
      notifyListeners();
      _publish();
    }
  }

  Set<CapabilityBlock> _heldBlocks() => {
    for (final block in {
      for (final item in _items?.items ?? const <AreaItem>[]) item.block,
      ..._desired.keys,
    })
      if (_isHeld(block)) block,
  };

  bool _isHeld(CapabilityBlock block) {
    final items = _items;
    if (items == null) return false;
    final own = items.items.where((item) => item.block == block);
    if (own.isNotEmpty) return own.any((item) => item.code.any(_heldCode));
    return _desired.containsKey(block) &&
        !items.liquidSkills.any(
          (skill) => block == (kind: BridgeConfigKind.skill, name: skill.name),
        );
  }

  bool _heldCode(String id) =>
      (_unkept?.contains(id) ?? true) || (checks?.isHeldBack(id) ?? false);

  Future<Map<CapabilityBlock, Object>> _forHost(
    String? address,
    String? environment,
    Set<CapabilityBlock> held,
    Map<CapabilityBlock, Object> desired,
    Map<CapabilityBlock, Object> current,
  ) async {
    if (held.isEmpty) return {...desired};
    final compared = await hosts.links
        .host(address, environment)
        .capabilitiesCompare(_items!.area, capabilitiesOf(desired));
    final differs = {
      for (final entry in compared.blocks)
        if (entry.state == .differs) blockOf(entry),
    };
    return {
      for (final MapEntry(:key, :value) in desired.entries)
        if (!held.contains(key)) key: value,
      for (final block in held)
        block: ?(differs.contains(block) ? desired[block] : current[block]),
    };
  }

  BridgeSent _sending(
    Set<CapabilityBlock> blocks,
    Map<CapabilityBlock, String?> ids,
  ) => BridgeSent(
    workspace: _items!.area,
    blocks: [
      for (final block in blocks)
        BridgeSentBlock(
          block: BridgeBlock(kind: block.kind, name: block.name),
          id: ids[block],
        ),
    ],
    own: const [],
  );

  Future<void> _apply(String? address, {_Host? compared}) async {
    final follows = _follows;
    if (follows == null || _firstOpen != null) return;
    if (_items!.undecided && compared == null) return;
    if (!following(address) || !online(address)) return;
    final host = _hostAt(address);
    if (compared != null && !identical(compared, host)) return;
    if (host.run case final run?) {
      host.again = true;
      return run;
    }
    await (host.run = _sendUntilCurrent(
      address,
      host,
      follows,
      decided: compared != null,
    ).whenComplete(() => host.run = null));
    if (_disposed) return;
    notifyListeners();
    _publish();
  }

  Future<void> _sendUntilCurrent(
    String? address,
    _Host host,
    BridgeFollows follows, {
    required bool decided,
  }) async {
    do {
      host.again = false;
      if (_items!.undecided && !decided) {
        unawaited(_checkFirstOpen().catchError(failed));
        break;
      }
      await _send(address, host, follows);
      decided = false;
    } while (host.again && !_disposed);
  }

  Future<bool> _onArea(
    String? address,
    String? environment,
    BridgeFollows follows,
  ) async {
    if (!_followingFolder(address)) return true;
    await hosts.refreshFollows(address);
    if (_followingFolder(address)) {
      await hosts.follow(address, follows, environment: environment);
    }
    return following(address);
  }

  Future<void> _send(String? address, _Host host, BridgeFollows follows) async {
    final desired = _desired;
    final ids = _ids;
    final sets = _sets;
    final held = _heldBlocks();
    final seen = {
      for (final MapEntry(key: block, value: seen) in host.seen.entries)
        if (!held.contains(block) && _stands(block, seen)) block: seen,
    };
    host
      ..sentAt = _clock()
      ..late = false
      ..answer?.cancel()
      ..answer = Timer(answerWithin, () {
        host.late = true;
        if (_disposed) return;
        notifyListeners();
        _publish();
      });
    try {
      final environment = host.environment;
      if (!await _onArea(address, environment, follows)) return;
      var brought = host.brought;
      if (brought == null || (await _unknown(brought)).isNotEmpty) {
        host.brought = null;
        final ids = _idsOf(await _setsOn(address, environment));
        host.lost = await _unknown(ids);
        if (host.asks) {
          host.failure = null;
          return;
        }
        brought = ids.difference(host.lost);
      }
      final current = await hosts.links
          .host(address, environment)
          .capabilitiesCurrent();
      final now = versionsOf(current);
      seen.removeWhere((block, choice) {
        final changed =
            !choice.replace &&
            !sameVersion(now[block], hostVersion(choice.report));
        if (changed && host.seen[block] == choice) host.seen.remove(block);
        return changed;
      });
      final send = await _forHost(address, environment, held, desired, now);
      final plan = await model.forHost(
        held: {...now.keys},
        sent: current.sent,
        sending: _sending({...send.keys, ...desired.keys}, ids),
        overwritten: {
          for (final MapEntry(key: block, value: choice) in seen.entries)
            if (choice.replace) block,
        },
      );
      for (final block in plan.leave.where(held.contains)) {
        send.remove(block);
        if (desired[block] case final version? when !now.containsKey(block)) {
          send[block] = version;
        }
      }
      final report = await hosts.links
          .host(address, environment)
          .capabilitiesApply(
            follows,
            capabilitiesOf(send, sets: sets, sent: plan.sent),
            [for (final choice in seen.values) choice.report],
            _blocks(plan.leave),
          );
      _record(host, send, report);
      host
        ..sets = setsText(sets)
        ..brought = brought
        ..lost = const {}
        ..accepted = const {}
        ..seen.removeWhere((block, choice) => seen[block] == choice);
      host.placing = false;
      final failures = report.blocks.where((entry) => entry.state == .failed);
      if (failures.isNotEmpty) {
        final stored = versionsOf(
          await hosts.links.host(address, environment).capabilitiesCurrent(),
        );
        host.placing = failures.every((entry) {
          final block = blockOf(entry);
          return storedVersion(block, stored[block], send[block]);
        });
      }
    } on Object catch (error) {
      if (seen.values.any((choice) => choice.replace)) {
        host
          ..seen.removeWhere((_, choice) => choice.replace)
          ..refusal = messageOf(error)
          ..again = true;
      } else if (online(address)) {
        host
          ..failure = messageOf(error)
          ..failedAt = _clock();
      }
    } finally {
      host
        ..answer?.cancel()
        ..answer = null
        ..sentAt = null
        ..late = false;
      if (host.placing && !_disposed && _stillHere(address, host)) {
        host.answer = Timer(const Duration(seconds: 30), () {
          if (_stillHere(address, host)) unawaited(_apply(address));
        });
      }
    }
  }

  void _record(
    _Host host,
    Map<CapabilityBlock, Object> sent,
    BridgeApplyReport report,
  ) {
    final known = {...?host.known};
    host.reports.clear();
    var failed = false;
    for (final entry in report.blocks) {
      final block = blockOf(entry);
      switch (entry.state) {
        case .applied:
          if (sent[block] case final version?) {
            known[block] = version;
          } else {
            known.remove(block);
          }
        case .differs:
          host.reports[block] = entry;
        case .failed:
          failed = true;
          host.reports[block] = entry;
        case .pending:
          break;
      }
    }
    final reported = {for (final entry in report.blocks) blockOf(entry)};
    known.removeWhere((block, _) => !reported.contains(block));
    host
      ..known = known
      ..assumed = null
      ..failure = null
      ..revision = report.revision
      ..newer = {
        for (final block in report.newer) (kind: block.kind, name: block.name),
      }
      ..values = report.values;
    if (failed) {
      host.failedAt = _clock();
    } else {
      host.appliedAt = _clock();
    }
  }

  bool _asks(String? address) =>
      _firstOpen == null && online(address) && _hosts[address]?.asks == true;

  void _accept(String? address, _Host host) {
    if (!_asks(address)) return;
    host.accepted = host.lost;
    unawaited(
      (_items!.undecided ? _checkFirstOpen() : _apply(address, compared: host))
          .catchError(failed),
    );
  }

  Future<void> _addSets(String? address, _Host host) async {
    if (!_asks(address) || host.adding) return;
    host.adding = true;
    try {
      await _takeSets(address, host);
    } on Object catch (error) {
      notice?.call(
        'Could not add the sets of ${nameOf(address)}. ${messageOf(error)}',
      );
    } finally {
      host.adding = false;
    }
  }

  Future<void> _takeSets(String? address, _Host host) async {
    final name = nameOf(address);
    final environment = host.environment;
    final held = await _setsOn(address, environment);
    final unknown = await _unknown(_idsOf(held));
    final sets = held == null
        ? null
        : BridgeHostSets(
            defaultSet: held.defaultSet,
            sets: [
              for (final set in held.sets)
                if (unknown.contains(set.id)) set,
            ],
            skills: held.skills,
            servers: held.servers,
            liquidSkills: held.liquidSkills,
          );
    final theirs = versionsOf(
      await hosts.links.host(address, environment).capabilitiesCurrent(),
    );
    final BridgeTakenOver(:created, :left) = await model.addSets(
      name,
      capabilitiesOf(theirs, sets: sets),
    );
    await _read(fresh: true);
    final config = {
      for (final BridgeSentBlock(:block) in created)
        (kind: block.kind, name: block.name):
            ?theirs[(kind: block.kind, name: block.name)],
    };
    _takenWhole(host, created, theirs);
    notice?.call(
      [
        'Took over ${takenText(config, sets, left)} from “$name”.',
        ...leftText(left, name),
      ].join(' '),
    );
    await _round();
  }

  void _takenWhole(
    _Host host,
    List<BridgeSentBlock> created,
    Map<CapabilityBlock, Object> theirs,
  ) {
    for (final BridgeSentBlock(:block, :id) in created) {
      final at = (kind: block.kind, name: block.name);
      host.seen[at] = (
        report: differing(at, theirs[at]),
        id: id,
        replace: false,
      );
    }
  }

  ItemOnHost? stateOf(String? address, CapabilityBlock block) {
    final host = _hostAt(address);
    if (_asks(address)) return const Waiting(asks: true);
    if (host.reports[block] case final report?
        when report.state == .failed || !_isHeld(block)) {
      return report.state == .failed
          ? Failed(report.error ?? host.failure ?? '')
          : Differs(report);
    }
    if (!_changed(host, block)) return null;
    if (host.failure case final failure? when online(address)) {
      return Failed(failure);
    }
    if (!online(address)) {
      return Waiting(since: host.offlineSince, offline: true);
    }
    if (host.late) return Waiting(since: host.sentAt, offline: false);
    return null;
  }

  bool _changed(_Host host, CapabilityBlock block) {
    if (_isHeld(block)) return false;
    final base = host.base ?? (host.assumed = {..._desired});
    return !sameVersion(_desired[block], base[block]);
  }

  bool _setsWait(String? address) {
    final host = _hostAt(address);
    final wanted = setsText(_sets);
    return (host.sets ??= wanted) != wanted && (!online(address) || host.late);
  }

  HostResult resultOf(CapabilityBlock block) => HostResult([
    for (final address in followers)
      if (stateOf(address, block) case final state?)
        (address: address, name: nameOf(address), state: state),
  ], followers.length);

  CapabilityBlock? blockOfItem(String itemId) {
    for (final item in _items?.items ?? const <AreaItem>[]) {
      if (item.id == itemId || item.files.containsKey(itemId)) {
        return item.block;
      }
    }
    return null;
  }

  String? holdingFileOf(String itemId) {
    final block = blockOfItem(itemId);
    if (block == null || !_isHeld(block)) return null;
    return [
      for (final item in _items!.items)
        if (item.block == block) ...item.code,
    ].where(_heldCode).firstOrNull;
  }

  String displayName(String itemId) {
    for (final item in _items?.items ?? const <AreaItem>[]) {
      if (item.id == itemId) return item.name;
      if (item.files[itemId] case final path?) return path;
    }
    return itemId;
  }

  List<HostQuestion> get questions => [
    for (final address in followers) ?_questionOf(address),
  ];

  HostQuestion? _questionOf(String? address) {
    final host = _hosts[address];
    if (host == null || _firstOpen != null || _asks(address)) return null;
    final found = [
      for (final MapEntry(key: block, value: report) in host.reports.entries)
        if (report.state == .differs && !_isHeld(block)) report,
    ];
    if (found.isEmpty) return null;
    return HostQuestion(
      address: address,
      name: nameOf(address),
      host: host,
      found: found,
      ours: {
        for (final report in found) blockOf(report): ?_desired[blockOf(report)],
      },
      newer: host.newer,
      revision: host.revision,
      offline: !online(address),
      away: host.away,
      others: [
        for (final other in followers)
          if (other != address) nameOf(other),
      ],
    );
  }

  List<HostFailure> get failures => [
    for (final address in followers)
      if (_failureOn(address) case final message?)
        (
          address: address,
          name: nameOf(address),
          placing: _hosts[address]?.placing ?? false,
          at: _hosts[address]?.failedAt ?? _clock(),
          message: message,
        ),
  ];

  String? _failureOn(String? address) {
    if (_items == null || _asks(address)) return null;
    String? message;
    for (final failed in _statesOn(address).whereType<Failed>()) {
      message = failed.message.isEmpty ? message ?? '' : failed.message;
    }
    return message ?? (online(address) ? _hosts[address]?.failure : null);
  }

  _Host _stillAsking(HostQuestion question) {
    final host = _hostAt(question.address);
    if (identical(host, question.host)) return host;
    throw StateError('Another agent host answers at this address now.');
  }

  Future<void> replace(HostQuestion question) async {
    if (!online(question.address)) {
      throw AgentHostsError(wentOffline(question.name));
    }
    final host = _stillAsking(question)..refusal = null;
    for (final report in question.found) {
      host.seen[blockOf(report)] = (report: report, id: null, replace: true);
    }
    try {
      await _apply(question.address);
    } finally {
      host.seen.removeWhere((_, seen) => seen.replace);
    }
    final refusal = host.refusal;
    if (refusal == null) return;
    final still = [
      for (final report in question.found)
        if (host.reports[blockOf(report)] case final now?) (report, now),
    ];
    if (still.isEmpty) return;
    final changed =
        still.length < question.found.length ||
        still.any((report) => !sameReport(report.$1, report.$2));
    throw AgentHostsError(changed ? changedAgain(question.name) : refusal);
  }

  Future<void> import(HostQuestion question) async {
    final host = _stillAsking(question);
    try {
      await model.takeOver(
        question.name,
        capabilitiesOf(question.ours),
        question.found,
      );
    } finally {
      await _read(fresh: true);
    }
    for (final report in question.found) {
      final block = blockOf(report);
      host.reports.remove(block);
      if (itemOf(block) case final id?) {
        final taken = differing(block, hostVersion(report));
        host.seen[block] = (report: taken, id: id, replace: false);
      }
    }
    final waiting = [
      for (final other in followers)
        if (other != question.address && !online(other)) nameOf(other),
    ];
    notice?.call(
      [
        'Imported ${plural(question.found.length, 'change')} from “${question.name}”.',
        if (waiting.isNotEmpty)
          '${listed(waiting)} ${waiting.length == 1 ? 'gets' : 'get'} ${question.found.length == 1 ? 'it' : 'them'} when ${waiting.length == 1 ? 'it is' : 'they are'} back.',
      ].join(' '),
    );
    await _round();
  }

  List<FootRow> get foot {
    final following = followers;
    if (_items == null) return const [];
    if (following.isEmpty) {
      return const [
        FootRow(
          address: null,
          name: 'None',
          text: 'Edits wait in the Workspace',
          kind: .none,
        ),
      ];
    }
    return [for (final address in following) ?_footOf(address)];
  }

  FootRow? _footOf(String? address) {
    FootRow row(String text, FootKind kind) => FootRow(
      address: address,
      name: nameOf(address),
      text: text,
      kind: kind,
    );
    if (_asks(address)) {
      final sets = plural(_hosts[address]!.lost.length, 'set');
      return row('Not applied · would lose $sets', .asks);
    }
    if (_failureOn(address) != null) {
      return row(
        _hosts[address]!.placing ? 'Not in use yet' : 'Can’t write',
        .failed,
      );
    }
    if (!online(address)) {
      if (_waits(address)) return row('Offline · changes wait', .offline);
      if (_hosts[address]?.known == null) {
        return row('Offline · not checked', .offline);
      }
    }
    return null;
  }

  List<ItemOnHost> _statesOn(String? address) => [
    for (final block in {
      ..._desired.keys,
      ...?_hosts[address]?.base?.keys,
      ...?_hosts[address]?.reports.keys,
    })
      ?stateOf(address, block),
  ];

  bool _waits(String? address) =>
      _setsWait(address) || _statesOn(address).any((state) => state is Waiting);

  void _publish() {
    if (_disposed) return;
    hosts.capabilitiesResults.value = {
      for (final address in followers) address: ?_resultOf(address),
    };
  }

  CapabilitiesResult? _resultOf(String? address) {
    final host = _hosts[address];
    if (host != null && _asks(address)) {
      return CapabilitiesResult(
        'Capabilities not applied',
        message: setsMissing(nameOf(address), host.lost.length),
        apply: () => _accept(address, host),
        addSets: () => unawaited(_addSets(address, host)),
      );
    }
    if (_failureOn(address) case final message?) {
      return CapabilitiesResult(
        'Capabilities failed ${formatClock(host?.failedAt ?? _clock())}',
        failed: true,
        message: message.isEmpty ? null : message,
        retry: () => unawaited(retry(address)),
      );
    }
    if (_questionOf(address) case final question? when !question.offline) {
      return CapabilitiesResult(
        'Capabilities changed there',
        message: changedOutside([question]),
        review: review,
      );
    }
    if (_waits(address)) return const CapabilitiesResult('Changes wait');
    if (!online(address) && host?.known == null) {
      return const CapabilitiesResult('Capabilities not checked');
    }
    if (host?.appliedAt case final at?) {
      return CapabilitiesResult('Capabilities applied ${formatClock(at)}');
    }
    return null;
  }

  Future<void> _checkFirstOpen() async {
    if (_checking) {
      _recheck = true;
      return;
    }
    _checking = true;
    try {
      do {
        _recheck = false;
        await _compareFirstOpen();
      } while (_recheck && !_disposed);
    } finally {
      _checking = false;
    }
  }

  Future<void> _compareFirstOpen() async {
    final items = _items;
    final follows = _follows;
    if (items == null || follows == null || !items.undecided) return;
    final held = <String?, Map<CapabilityBlock, Object>>{};
    final compared = _compared = {
      for (final address in followers)
        if (online(address)) address: _hostAt(address),
    };
    final sets = <String?, BridgeHostSets?>{};
    final lost = <String?, Set<String>?>{};
    for (final MapEntry(key: address, value: host) in compared.entries) {
      final environment = host.environment;
      try {
        if (!await _onArea(address, environment, follows)) continue;
        final report = await hosts.links
            .host(address, environment)
            .capabilitiesCompare(items.area, capabilitiesOf(_desired));
        try {
          sets[address] = await _setsOn(address, environment);
          lost[address] = await _unknown(_idsOf(sets[address]));
        } on Object {
          lost[address] = null;
        }
        final current = await hosts.links
            .host(address, environment)
            .capabilitiesCurrent();
        final now = versionsOf(current);
        final plan = await model.forHost(
          held: {...now.keys},
          sent: current.sent,
          sending: _sending({..._desired.keys}, _ids),
          overwritten: const {},
        );
        held[address] = {
          ...configOf(report, items),
          for (final block in plan.leave) block: ?now[block],
        };
      } on Object catch (error) {
        host
          ..failure = messageOf(error)
          ..failedAt = _clock();
      }
    }
    if (_disposed || _recheck || _items?.undecided == false) return;
    final holding = {
      for (final MapEntry(:key, :value) in held.entries)
        if (value.isNotEmpty ||
            !compared[key]!.accepted.containsAll(lost[key] ?? const {}))
          key: value,
    };
    if (holding.isEmpty) {
      _setFirstOpen(null);
      await Future.wait([
        for (final address in held.keys)
          _apply(address, compared: compared[address]),
      ]);
      return;
    }
    final versions = holding.values.toList();
    final agree = versions.every(
      (version) => sameConfig(version, versions.first),
    );
    Map<String?, _Host> all() => {
      for (final address in holding.keys)
        if (_stillHere(address, compared[address]!))
          address: compared[address]!,
    };
    final untouched = agree && !_undecided && await model.untouched();
    if (_disposed || _recheck || _items?.undecided == false) return;
    if (untouched) {
      for (final from in threadsFirst(holding.keys.toList())) {
        if (holding.keys.any((other) => _lostWith(lost, other, from) != 0)) {
          continue;
        }
        await _import(from, holding[from]!, sets[from], all(), () {
          compared[from]!.accepted = lost[from]!;
        });
        return;
      }
    }
    Future<void> takeOver(String? address) async {
      if (!_stillHere(address, compared[address]!)) return;
      final config = held[address]!;
      final agreed = agree && config.isNotEmpty
          ? all()
          : {address: compared[address]!};
      await _import(address, config, sets[address], agreed, () {
        for (final MapEntry(:key, :value) in lost.entries) {
          final host = compared[key]!;
          if (value != null &&
              _stillHere(key, host) &&
              (config.isNotEmpty || key == address)) {
            host.accepted = value;
          }
        }
      });
    }

    _setFirstOpen(
      _firstOpenOf(held, lost, threadsFirst(holding.keys.toList()), takeOver),
    );
  }

  Set<String> _idsOf(BridgeHostSets? sets) => {
    for (final set in sets?.sets ?? const <BridgeHostSet>[]) set.id,
  };

  Future<BridgeHostSets?> _setsOn(String? address, String? environment) async =>
      (await hosts.links.host(address, environment).capabilitiesSets()).sets;

  Future<Set<String>> _unknown(Set<String> ids) async =>
      ids.isEmpty ? ids : await model.unknownSets(ids);

  int? _lostWith(
    Map<String?, Set<String>?> lost,
    String? address,
    String? chosen,
  ) => lost[address]?.difference(lost[chosen] ?? const {}).length;

  List<String?> threadsFirst(List<String?> addresses) {
    final threads = hosts.value.activeAddress;
    return [
      if (addresses.contains(threads)) threads,
      for (final address in hosts.addresses)
        if (address != threads && addresses.contains(address)) address,
    ];
  }

  FirstOpen _firstOpenOf(
    Map<String?, Map<CapabilityBlock, Object>> held,
    Map<String?, Set<String>?> lost,
    List<String?> choices,
    Future<void> Function(String? address) takeOver,
  ) {
    final primary = choices.first;
    final order = [
      ...choices,
      for (final address in threadsFirst(held.keys.toList()))
        if (!choices.contains(address)) address,
    ];
    return FirstOpen(
      area: _follows?.name ?? '',
      followers: [for (final address in followers) nameOf(address)],
      hosts: [
        for (final address in order)
          FirstOpenHost(
            address: address,
            name: nameOf(address),
            threads: address == hosts.value.activeAddress,
            primary: address == primary,
            counts: countsOf(held[address]!),
            differs: address == primary
                ? null
                : differenceCount(held[address]!, held[primary]!),
            differsFrom: nameOf(primary),
            setsWarning: switch ([
              if (!choices.contains(address) && lost[address] != null)
                0
              else
                for (final other in choices)
                  _lostWith(lost, address, other) ?? -1,
            ].reduce(max)) {
              0 => null,
              -1 => setsWarning(nameOf(address), null),
              final count => setsOnlyFrom(nameOf(address), count),
            },
            takeOver: choices.contains(address)
                ? () => takeOver(address)
                : null,
          ),
        for (final address in followers)
          if (!held.containsKey(address))
            FirstOpenHost(
              address: address,
              name: nameOf(address),
              threads: address == hosts.value.activeAddress,
              primary: false,
              offlineSince: _hosts[address]?.offlineSince ?? _clock(),
            ),
      ],
      startEmpty: _startEmpty,
    );
  }

  Future<void> _import(
    String? address,
    Map<CapabilityBlock, Object> config,
    BridgeHostSets? sets,
    Map<String?, _Host> agreed, [
    void Function()? taken,
  ]) async {
    final name = nameOf(address);
    final BridgeTakenOver(:created, :left) = await model.import(
      name,
      capabilitiesOf(config, sets: sets),
    );
    _setFirstOpen(null);
    await _read(fresh: true);
    taken?.call();
    for (final host in agreed.values) {
      _takenWhole(host, created, config);
    }
    final same = [
      for (final other in agreed.keys)
        if (other != address) nameOf(other),
    ];
    final later = [
      for (final other in followers)
        if (other != address && !online(other)) nameOf(other),
    ];
    notice?.call(
      [
        'Took over ${takenText(config, sets, left)} from “$name”.',
        ...leftText(left, name),
        if (same.isNotEmpty)
          '${listed(same)} ${same.length == 1 ? 'has' : 'have'} the same${later.isEmpty ? '.' : ';'}',
        if (later.isNotEmpty)
          '${listed(later)} ${later.length == 1 ? 'is' : 'are'} compared when ${later.length == 1 ? 'it is' : 'they are'} back.',
      ].join(' '),
    );
    await _round();
  }

  Future<void> _startEmpty() async {
    await model.startEmpty();
    _setFirstOpen(null);
    await _read(fresh: true);
    await _round();
  }

  void _setFirstOpen(FirstOpen? next) {
    if (_disposed || (_firstOpen == null && next == null)) return;
    _firstOpen = next;
    _undecided |= next != null;
    notifyListeners();
    _publish();
  }

  @override
  void dispose() {
    _disposed = true;
    _edit?.cancel();
    for (final host in _hosts.values) {
      host.answer?.cancel();
    }
    hosts.removeListener(_hostsChanged);
    hosts.links.connections.removeListener(_hostsChanged);
    checks?.removeListener(edited);
    super.dispose();
  }
}
