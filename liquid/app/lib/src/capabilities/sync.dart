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
import 'set_changes.dart';
import 'sync_report.dart';

export 'sync_report.dart';

const answerWithin = Duration(seconds: 10);
const _settle = Duration(milliseconds: 500);

typedef ForHost = ({Set<CapabilityBlock> leave, BridgeSent sent});

typedef _Choice = ({
  String? id,
  Object? version,
  bool overwrites,
  String? takeOver,
});

abstract interface class CapabilitiesModel {
  Future<AreaItems> items({bool fresh = false});

  Future<BridgeCapabilities> export();

  Future<List<BridgeCodeReview>> codeReviews();

  Future<String?> takeOver(String host, BridgeBlockReport block);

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
      AreaItem(entry.id, (
        kind: BridgeConfigKind.instruction,
        name: entry.name,
      ), entry.name),
    for (final skill in tree.skills)
      AreaItem(
        skill.id,
        (kind: BridgeConfigKind.skill, name: skill.name),
        skill.name,
        files: {for (final file in skill.files) file.id: file.name},
        code: {
          for (final file in skill.files)
            if (file.kind == BridgeCapabilityKind.skillCode) file.id,
        },
      ),
    for (final entry in tree.mcpServers)
      AreaItem(
        entry.id,
        (kind: BridgeConfigKind.mcpServer, name: serverName(entry.name)),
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

class LiquidCapabilities implements CapabilitiesModel {
  const LiquidCapabilities(this.workspace, {this.tree});

  final LiquidWorkspace workspace;
  final BridgeCapabilityTree? Function()? tree;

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
  Future<String?> takeOver(String host, BridgeBlockReport block) =>
      workspace.capabilitiesTakeOver(host: host, block: block);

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

class _Host {
  _Host(this.environment);

  String? environment;
  Map<CapabilityBlock, Object>? known;
  Map<CapabilityBlock, Object>? assumed;
  ({BridgeHostSets? sets})? held;
  final reports = <CapabilityBlock, BridgeBlockReport>{};
  final overwrite = <CapabilityBlock, _Choice>{};
  String? failure;
  DateTime? failedAt;
  DateTime? appliedAt;
  DateTime? offlineSince;
  DateTime? sentAt;
  bool late = false;
  bool running = false;
  bool adding = false;
  bool again = false;
  Timer? answer;
  List<BridgeValueKeys> values = const [];
  Set<String> lost = const {};
  Set<String> accepted = const {};
  Set<String>? brought;

  bool get asks => brought == null && !accepted.containsAll(lost);

  void leave() {
    known = null;
    reports.clear();
    overwrite.clear();
    lost = const {};
    accepted = const {};
    brought = null;
  }

  Map<CapabilityBlock, Object>? get base => known ?? assumed;
}

class CapabilitiesSync extends ChangeNotifier {
  CapabilitiesSync({
    required this.hosts,
    required this.model,
    required this.folder,
    required this.failed,
    this.checks,
    this.notice,
    DateTime Function()? clock,
  }) : _clock = clock ?? DateTime.now {
    hosts.addListener(_hostsChanged);
    hosts.links.connections.addListener(_hostsChanged);
    checks?.addListener(edited);
  }

  final AgentHostsController hosts;
  final CapabilitiesModel model;
  final String folder;
  final void Function(Object error) failed;
  final CodeChecks? checks;
  final void Function(String text)? notice;
  final DateTime Function() _clock;

  AreaItems? _items;
  Map<CapabilityBlock, Object> _desired = const {};
  Map<CapabilityBlock, String?> _ids = const {};
  List<BridgeTakenBlock> _taken = const [];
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

  String? _idAt(CapabilityBlock block) =>
      _items?.items.where((item) => item.block == block).firstOrNull?.id;

  bool _stands(CapabilityBlock block, _Choice choice) =>
      choice.id == _idAt(block) &&
      (choice.takeOver == null ||
          _taken.any((taken) => taken.takeOver == choice.takeOver));

  BridgeFollows? get _follows => switch (_items) {
    final items? => BridgeFollows(
      workspace: items.area,
      name: hosts.workspaces().current.name,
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
    _taken = export.sent?.taken ?? const [];
    _sets = export.sets;
    _unkept = unkept;
    for (final host in _hosts.values) {
      host.overwrite.removeWhere((block, choice) => !_stands(block, choice));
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
        host.held ??= (sets: export.sets);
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
            mcpServer: item.block.kind == BridgeConfigKind.mcpServer,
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
        host.offlineSince = null;
        changed = true;
        if (following(address)) {
          if (_items!.undecided) {
            unawaited(_checkFirstOpen().catchError(failed));
          } else {
            unawaited(_apply(address));
          }
        }
      } else if (up && following(address) && host.known == null) {
        if (!_items!.undecided && !host.running) {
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

  Set<CapabilityBlock> _heldBlocks() {
    final items = _items;
    if (items == null) return const {};
    final listed = {
      for (final item in items.items) item.block,
      for (final skill in items.liquidSkills)
        (kind: BridgeConfigKind.skill, name: skill.name),
    };
    return {
      for (final item in items.items)
        if (item.code.any(_heldCode)) item.block,
      for (final block in _desired.keys)
        if (!listed.contains(block)) block,
    };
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
    final compared = await hosts.links.compare(
      address,
      _items!.area,
      capabilitiesOf(desired),
      environment: environment,
    );
    final differs = {
      for (final entry in compared.blocks)
        if (entry.state == BridgeBlockState.differs) blockOf(entry),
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
    List<BridgeTakenBlock> taken,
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
    taken: taken,
  );

  Future<void> _apply(String? address, {_Host? compared}) async {
    final follows = _follows;
    if (follows == null || _firstOpen != null) return;
    if (_items!.undecided && compared == null) return;
    if (!following(address) || !online(address)) return;
    final host = _hostAt(address);
    if (compared != null && !identical(compared, host)) return;
    if (host.running) {
      host.again = true;
      return;
    }
    host.running = true;
    try {
      do {
        host.again = false;
        if (_items!.undecided && compared == null) {
          unawaited(_checkFirstOpen().catchError(failed));
          break;
        }
        await _send(address, host, follows);
        compared = null;
      } while (host.again && !_disposed);
    } finally {
      host.running = false;
    }
    if (_disposed) return;
    notifyListeners();
    _publish();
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
    final taken = _taken;
    final sets = _sets;
    final held = _heldBlocks();
    final chosen = {
      for (final MapEntry(key: block, value: choice) in host.overwrite.entries)
        if (!held.contains(block) && _stands(block, choice)) block: choice,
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
      final current = await hosts.links.current(
        address,
        environment: environment,
      );
      final now = versionsOf(current);
      chosen.removeWhere((block, choice) {
        final changed = !sameVersion(now[block], choice.version);
        if (changed && host.overwrite[block] == choice) {
          host.overwrite.remove(block);
        }
        return changed;
      });
      final overwrite = {
        ...chosen.keys,
        for (final skill in _items?.liquidSkills ?? const <BridgeSkill>[])
          (kind: BridgeConfigKind.skill, name: skill.name),
      };
      final send = await _forHost(address, environment, held, desired, now);
      final wanted = {...send.keys, ...desired.keys};
      now.removeWhere(
        (block, _) => overwrite.contains(block) && !wanted.contains(block),
      );
      final plan = await model.forHost(
        held: {...now.keys},
        sent: current.sent,
        sending: _sending(wanted, ids, taken),
        overwritten: {
          for (final MapEntry(key: block, value: choice) in chosen.entries)
            if (choice.overwrites) block,
        },
      );
      for (final block in plan.leave.where(held.contains)) {
        send.remove(block);
        if (desired[block] case final version? when !now.containsKey(block)) {
          send[block] = version;
        }
      }
      final report = await hosts.links.apply(
        address,
        follows,
        capabilitiesOf(send, sets: sets, sent: plan.sent),
        _blocks(overwrite),
        _blocks(plan.leave),
        environment: environment,
      );
      _record(host, send, report);
      host
        ..held = (sets: sets)
        ..brought = brought
        ..lost = const {}
        ..accepted = const {}
        ..overwrite.removeWhere((block, choice) => chosen[block] == choice);
    } on Object catch (error) {
      if (online(address)) {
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
        case BridgeBlockState.applied:
          if (sent[block] case final version?) {
            known[block] = version;
          } else {
            known.remove(block);
          }
        case BridgeBlockState.differs:
          host.reports[block] = entry;
        case BridgeBlockState.failed:
          failed = true;
          host.reports[block] = entry;
        case BridgeBlockState.pending:
          break;
      }
    }
    final reported = {for (final entry in report.blocks) blockOf(entry)};
    known.removeWhere((block, _) => !reported.contains(block));
    host
      ..known = known
      ..assumed = null
      ..failure = null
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
      await hosts.links.current(address, environment: environment),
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
        'Took over ${takenText(config, sets, left)} from $name.',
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
      host.overwrite[at] = (
        id: id,
        version: theirs[at],
        overwrites: false,
        takeOver: null,
      );
    }
  }

  ItemOnHost? stateOf(String? address, CapabilityBlock block) {
    final host = _hostAt(address);
    if (_asks(address)) return const Waiting(asks: true);
    if (host.reports[block] case final report?) {
      return report.state == BridgeBlockState.failed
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
    if (_heldBlocks().contains(block)) return false;
    final base = host.base ?? (host.assumed = {..._desired});
    return !sameVersion(_desired[block], base[block]);
  }

  int _waitingSets(String? address) {
    final host = _hostAt(address);
    final held = host.held ??= (sets: _sets);
    return online(address) && !host.late ? 0 : setChanges(held.sets, _sets);
  }

  HostResult resultOf(CapabilityBlock block) => HostResult([
    for (final address in followers)
      if (stateOf(address, block) case final state?)
        (address: address, name: nameOf(address), state: state),
  ], followers.length);

  CapabilityBlock? blockOfItem(String itemId) {
    if (hostOnlyBlock(itemId) case final block?) return block;
    for (final item in _items?.items ?? const <AreaItem>[]) {
      if (item.id == itemId || item.files.containsKey(itemId)) {
        return item.block;
      }
    }
    return null;
  }

  String? holdingFileOf(String itemId) {
    final block = blockOfItem(itemId);
    if (block == null || !_heldBlocks().contains(block)) return null;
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
    return switch (hostOnlyBlock(itemId)) {
      final block? => shownName(block),
      null => itemId,
    };
  }

  String nameOfBlock(CapabilityBlock block) =>
      _items?.items.where((item) => item.block == block).firstOrNull?.name ??
      shownName(block);

  String? rowMark(String itemId) {
    final block = blockOfItem(itemId);
    if (block == null) return null;
    final differs = resultOf(block).differs;
    if (differs.isEmpty) return null;
    final path = _items?.items
        .where((item) => item.files.containsKey(itemId))
        .firstOrNull
        ?.files[itemId];
    if (path == null) return 'Differs';
    final ours = _desired[block];
    for (final (address: _, name: _, :state) in differs) {
      final theirs = hostVersion((state as Differs).report);
      final mine = ours is Map<String, String> ? ours[path] : null;
      final their = theirs is Map<String, String> ? theirs[path] : null;
      if (mine != their) return 'Differs';
    }
    return null;
  }

  List<AreaItem> get hostOnly {
    final found = <CapabilityBlock>{};
    for (final address in followers) {
      for (final report
          in _hosts[address]?.reports.values ?? const <BridgeBlockReport>[]) {
        final block = blockOf(report);
        if (report.state == BridgeBlockState.differs &&
            _desired[block] == null &&
            hostVersion(report) != null &&
            !(_items?.items.any((item) => item.block == block) ?? false)) {
          found.add(block);
        }
      }
    }
    return [
      for (final block in found)
        AreaItem(hostOnlyId(block), block, shownName(block)),
    ];
  }

  Future<void> takeOver(String? address, CapabilityBlock block) async {
    final host = _hosts[address];
    final report = host?.reports[block];
    if (host == null || report == null) return;
    final name = nameOfBlock(block);
    final taken = await model.takeOver(nameOf(address), report);
    host.reports.remove(block);
    await _read(fresh: true);
    if (_idAt(block) case final id?) {
      host.overwrite[block] = (
        id: id,
        version: hostVersion(report),
        overwrites: false,
        takeOver: taken,
      );
    }
    final waiting = [
      for (final other in followers)
        if (other != address && !online(other)) nameOf(other),
    ];
    notice?.call(
      [
        'Took over $name from ${nameOf(address)}.',
        if (waiting.isNotEmpty)
          '${listed(waiting)} ${waiting.length == 1 ? 'gets' : 'get'} it when ${waiting.length == 1 ? 'it is' : 'they are'} back.',
      ].join(' '),
    );
    await _round();
  }

  Future<void> Function() overwriter(String? address, CapabilityBlock block) {
    final host = _hostAt(address);
    final id = _idAt(block);
    final report = host.reports[block];
    final version = report == null ? null : hostVersion(report);
    return () async {
      if (!identical(host, _hostAt(address))) {
        throw StateError('Another agent host answers at this address now.');
      }
      host.overwrite[block] = (
        id: id,
        version: version,
        overwrites: true,
        takeOver: null,
      );
      await _apply(address);
    };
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
          kind: FootKind.none,
        ),
      ];
    }
    final blocks = {..._desired.keys};
    return [for (final address in following) ?_footOf(address, blocks)];
  }

  FootRow? _footOf(String? address, Set<CapabilityBlock> blocks) {
    if (_asks(address)) {
      final sets = plural(_hosts[address]!.lost.length, 'set');
      return FootRow(
        address: address,
        name: nameOf(address),
        text: 'Not applied · would lose $sets',
        kind: FootKind.asks,
      );
    }
    final host = _hosts[address];
    final refused = online(address) && host?.failure != null;
    var failed = refused ? setChanges(host?.held?.sets, _sets) : 0;
    var waiting = _waitingSets(address);
    for (final block in {...blocks, ...?host?.reports.keys}) {
      switch (stateOf(address, block)) {
        case Failed():
          failed++;
        case Waiting(offline: true):
          waiting++;
        default:
      }
    }
    if (refused || failed > 0) {
      return FootRow(
        address: address,
        name: nameOf(address),
        text: ['Can’t write', if (failed > 0) '$failed failed'].join(' · '),
        kind: FootKind.failed,
      );
    }
    if (waiting > 0 && !online(address)) {
      return FootRow(
        address: address,
        name: nameOf(address),
        text: 'Offline · ${changesWait(waiting)}',
        kind: FootKind.offline,
      );
    }
    return null;
  }

  void _publish() {
    if (_disposed) return;
    final blocks = {..._desired.keys};
    hosts.capabilitiesResults.value = {
      for (final address in followers) address: ?_resultOf(address, blocks),
    };
  }

  CapabilitiesResult? _resultOf(String? address, Set<CapabilityBlock> blocks) {
    final host = _hosts[address];
    if (host != null && _asks(address)) {
      return CapabilitiesResult(
        'Capabilities not applied',
        message: setsMissing(nameOf(address), host.lost.length),
        apply: () => _accept(address, host),
        addSets: () => unawaited(_addSets(address, host)),
      );
    }
    var waiting = _waitingSets(address);
    String? message;
    for (final block in {...blocks, ...?host?.reports.keys}) {
      switch (stateOf(address, block)) {
        case Failed(message: final text) when text.isNotEmpty:
          message = text;
        case Failed():
          message ??= '';
        case Waiting():
          waiting++;
        default:
      }
    }
    if (online(address)) message ??= host?.failure;
    if (message != null) {
      return CapabilitiesResult(
        'Capabilities failed ${formatClock(host?.failedAt ?? _clock())}',
        failed: true,
        message: message.isEmpty ? null : message,
        retry: () => unawaited(retry(address)),
      );
    }
    if (waiting > 0) return CapabilitiesResult(changesWait(waiting));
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
        final report = await hosts.links.compare(
          address,
          items.area,
          capabilitiesOf(_desired),
          environment: environment,
        );
        try {
          sets[address] = await _setsOn(address, environment);
          lost[address] = await _unknown(_idsOf(sets[address]));
        } on Object {
          lost[address] = null;
        }
        final current = await hosts.links.current(
          address,
          environment: environment,
        );
        final now = versionsOf(current);
        final plan = await model.forHost(
          held: {...now.keys},
          sent: current.sent,
          sending: _sending({..._desired.keys}, _ids, _taken),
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
      (await hosts.links.sets(address, environment: environment)).sets;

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
        'Took over ${takenText(config, sets, left)} from $name.',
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

String changesWait(int count) =>
    count == 1 ? '1 change waits' : '$count changes wait';
