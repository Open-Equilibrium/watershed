import 'dart:async';

import 'package:flutter/widgets.dart';

import '../rust/api/capabilities.dart';
import '../rust/api/capabilities_area.dart';
import '../rust/api/handoff.dart' show BridgeConfigKind;
import '../rust/api/replica.dart';
import '../rust/api/workspace.dart';
import '../session/session_state.dart' show NoticeLevel;
import '../workspace/follow.dart';
import '../workspace/workspace_state.dart';
import 'sync_report.dart';

Widget? _noPart(String _) => null;

String? _noMark(String _) => null;

Widget? _nothing() => null;

List<String> _noHosts() => const [];

List<AreaItem> _noItems() => const [];

class Quiet implements Listenable {
  const Quiet();

  @override
  void addListener(VoidCallback listener) {}

  @override
  void removeListener(VoidCallback listener) {}
}

class CapabilitySeams {
  const CapabilitySeams({
    this.hostPart = _noPart,
    this.githubNotice = _noPart,
    this.rowMark = _noMark,
    this.sidebarFoot = _nothing,
    this.firstOpen = _nothing,
    this.codeEditor,
    this.checkSlot = _noPart,
    this.hosts = _noHosts,
    this.hostOnly = _noItems,
    this.changes = const Quiet(),
  });

  final Widget? Function(String itemId) hostPart;
  final Widget? Function(String itemId) githubNotice;
  final String? Function(String itemId) rowMark;
  final Widget? Function() sidebarFoot;
  final Widget? Function() firstOpen;
  final Widget Function(String codeId, String fileName)? codeEditor;
  final Widget? Function(String codeId) checkSlot;
  final List<String> Function() hosts;
  final List<AreaItem> Function() hostOnly;
  final Listenable changes;
}

const liquidPrefix = 'liquid:';

class CapabilityItem {
  const CapabilityItem({
    required this.id,
    required this.kind,
    required this.name,
    this.edited,
    this.skill,
    this.liquid,
    this.text,
    this.hostOnly = false,
  });

  final String id;
  final BridgeCapabilityKind kind;
  final String name;
  final BridgeCapabilityEdit? edited;
  final BridgeSkillEntry? skill;
  final BridgeSkill? liquid;
  final String? text;
  final bool hostOnly;

  bool get page =>
      liquid == null &&
      !hostOnly &&
      (kind == BridgeCapabilityKind.instruction ||
          kind == BridgeCapabilityKind.skill ||
          kind == BridgeCapabilityKind.skillPage);

  String get fileName => name.split('/').last;
}

String liquidId(String skill, [String? file]) =>
    file == null ? '$liquidPrefix$skill' : '$liquidPrefix$skill/$file';

class CapabilitiesState {
  CapabilitiesState(
    this.api,
    this.workspace, {
    this.seams = const CapabilitySeams(),
  }) {
    _changes = follow(
      api,
      const BridgeResource(kind: BridgeResourceKind.capabilities),
    ).listen((_) => unawaited(load()), onError: workspace.readFailed);
  }

  final LiquidWorkspace api;
  final WorkspaceState workspace;
  final CapabilitySeams seams;

  final tree = ValueNotifier<BridgeCapabilityTree?>(null);
  final selected = ValueNotifier<String?>(null);
  final expanded = ValueNotifier<Set<String>>(const {});
  final titleRefusal = ValueNotifier<({String item, String text})?>(null);
  String? fresh;

  late final StreamSubscription<BridgeChange> _changes;
  bool _loading = false;
  bool _again = false;
  bool _disposed = false;

  void statusNotice(String text, {VoidCallback? open}) =>
      workspace.notify?.call(NoticeLevel.info, text, open: open);

  Future<void> load() async {
    if (_loading) {
      _again = true;
      return;
    }
    _loading = true;
    try {
      do {
        _again = false;
        final read = await api.capabilities();
        if (_disposed) return;
        tree.value = read;
        workspace.followArea(read.area);
      } while (_again);
      if (selected.value == null || find(selected.value!) == null) {
        selected.value = _first;
      }
    } on Object catch (error) {
      workspace.report('Liquid could not read the Capabilities: $error');
    } finally {
      _loading = false;
    }
  }

  String? get _first {
    final read = tree.value;
    if (read == null) return null;
    return read.instructions.firstOrNull?.id ??
        read.skills.firstOrNull?.id ??
        read.mcpServers.firstOrNull?.id;
  }

  CapabilityItem? find(String id) {
    final read = tree.value;
    if (read == null) return null;
    for (final entry in read.instructions) {
      if (entry.id == id) return _item(entry);
    }
    for (final skill in read.skills) {
      if (skill.id == id) {
        return CapabilityItem(
          id: skill.id,
          kind: BridgeCapabilityKind.skill,
          name: skill.name,
          edited: skill.edited,
          skill: skill,
        );
      }
      for (final file in skill.files) {
        if (file.id == id) return _item(file, skill: skill);
      }
    }
    for (final entry in read.mcpServers) {
      if (entry.id == id) return _item(entry);
    }
    for (final skill in read.liquidSkills) {
      if (liquidId(skill.name) == id) {
        return CapabilityItem(
          id: id,
          kind: BridgeCapabilityKind.skill,
          name: skill.name,
          liquid: skill,
          text: _text(skill, 'SKILL.md'),
        );
      }
      for (final file in skill.files) {
        if (liquidId(skill.name, file.name) == id) {
          return CapabilityItem(
            id: id,
            kind: BridgeCapabilityKind.skillCode,
            name: file.name,
            liquid: skill,
            text: file.text,
          );
        }
      }
    }
    for (final item in seams.hostOnly()) {
      if (item.id == id) {
        return CapabilityItem(
          id: id,
          kind: switch (item.block.kind) {
            BridgeConfigKind.instruction => BridgeCapabilityKind.instruction,
            BridgeConfigKind.skill => BridgeCapabilityKind.skill,
            BridgeConfigKind.mcpServer => BridgeCapabilityKind.mcpServer,
          },
          name: item.name,
          hostOnly: true,
        );
      }
    }
    return null;
  }

  static String? _text(BridgeSkill skill, String name) =>
      skill.files.where((file) => file.name == name).firstOrNull?.text;

  static CapabilityItem _item(
    BridgeCapabilityEntry entry, {
    BridgeSkillEntry? skill,
  }) => CapabilityItem(
    id: entry.id,
    kind: entry.kind,
    name: entry.name,
    edited: entry.edited,
    skill: skill,
  );

  void select(String id) {
    if (id != selected.value) titleRefusal.value = null;
    final item = find(id);
    if (item?.skill case final skill?
        when item!.kind != BridgeCapabilityKind.skill) {
      expanded.value = {...expanded.value, skill.id};
    }
    if (item?.liquid case final liquid?
        when item!.kind != BridgeCapabilityKind.skill) {
      expanded.value = {...expanded.value, liquidId(liquid.name)};
    }
    selected.value = id;
  }

  void toggle(String folder, {bool? open}) {
    final next = {...expanded.value};
    final opening = open ?? !next.contains(folder);
    if (opening) {
      next.add(folder);
    } else {
      next.remove(folder);
    }
    expanded.value = next;
  }

  Future<String?> _create(Future<String> Function() create, String what) async {
    try {
      final id = await workspace.track(create());
      await load();
      return id;
    } on Object catch (error) {
      workspace.report('Liquid did not create this $what: $error');
      return null;
    }
  }

  Future<void> newInstruction() async {
    final id = await _create(api.capabilitiesNewInstruction, 'instruction');
    if (id == null) return;
    fresh = id;
    select(id);
  }

  Future<String?> newSkill(String name, String description) async {
    final id = await _create(
      () => api.capabilitiesNewSkill(name: name, description: description),
      'skill',
    );
    if (id != null) select(id);
    return id;
  }

  Future<String?> addFile(String skill, String path) async {
    final id = await _create(
      () => api.capabilitiesAddSkillFile(skill: skill, path: path),
      'file',
    );
    if (id != null) select(id);
    return id;
  }

  Future<String?> newMcpServer(String name, {required bool url}) async {
    final id = await _create(
      () => api.capabilitiesNewMcpServer(name: name, url: url),
      'MCP server',
    );
    if (id != null) select(id);
    return id;
  }

  Future<void> rename(String id, String name) async {
    await workspace.track(api.capabilitiesRename(item: id, name: name));
    await load();
  }

  Future<void> retitle(String id, String name) async {
    String? refused;
    try {
      await rename(id, name);
    } on Object catch (error) {
      refused = '$error';
    }
    if (_disposed) return;
    titleRefusal.value = refused == null ? null : (item: id, text: refused);
  }

  Future<void> renameAsked(String id, String name) async {
    try {
      await rename(id, name);
    } on Object catch (error) {
      workspace.report('Liquid did not rename this: $error');
    }
  }

  Future<void> delete(String id) async {
    final read = tree.value;
    final order = [
      ...?read?.instructions.map((entry) => entry.id),
      for (final skill in read?.skills ?? const <BridgeSkillEntry>[]) ...[
        skill.id,
        ...skill.files.map((file) => file.id),
      ],
      ...?read?.mcpServers.map((entry) => entry.id),
    ];
    try {
      await workspace.track(api.capabilitiesDelete(item: id));
    } on Object catch (error) {
      workspace.report('Liquid did not delete this: $error');
      return;
    }
    if (selected.value == id || find(selected.value ?? '')?.skill?.id == id) {
      final at = order.indexOf(id);
      selected.value = at > 0 ? order[at - 1] : null;
    }
    await load();
  }

  Future<void> setDescription(String skill, String description) async {
    try {
      await workspace.track(
        api.capabilitiesSetDescription(skill: skill, description: description),
      );
    } on Object catch (error) {
      workspace.report('Liquid did not save the description: $error');
    }
  }

  void dispose() {
    _disposed = true;
    unawaited(_changes.cancel());
    tree.dispose();
    selected.dispose();
    expanded.dispose();
    titleRefusal.dispose();
  }
}
