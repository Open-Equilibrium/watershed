import 'dart:async';

import 'package:flutter/widgets.dart';

import '../rust/api/capabilities_area.dart';
import '../rust/api/replica.dart';
import '../rust/api/workspace.dart';
import '../session/session_state.dart' show NoticeLevel;
import '../workspace/follow.dart';
import '../workspace/workspace_state.dart';
import 'catalog.dart';
import 'sync_report.dart';

export 'catalog.dart';

Widget? _noPart(String _) => null;

String? _noMark(String _) => null;

Widget? _nothing() => null;

List<String> _noHosts() => const [];

List<AreaItem> _noItems() => const [];

int _noChanges(String _) => 0;

Future<int?> _noThreads(String _) async => null;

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
    this.changeCount = _noChanges,
    this.threadsWith = _noThreads,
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
  final int Function(String itemId) changeCount;
  final Future<int?> Function(String setId) threadsWith;
  final Widget? Function() sidebarFoot;
  final Widget? Function() firstOpen;
  final Widget Function(String codeId, String fileName)? codeEditor;
  final Widget? Function(String codeId) checkSlot;
  final List<String> Function() hosts;
  final List<AreaItem> Function() hostOnly;
  final Listenable changes;
}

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
  final notes = ValueNotifier(const SkillNotes());
  final expanded = ValueNotifier<Set<String>>(const {});
  final folded = ValueNotifier<Set<String>>(const {});
  final asJson = ValueNotifier<String?>(null);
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
      if (!_shows(selected.value)) selected.value = _first;
      unawaited(_readNotes());
    } on Object catch (error) {
      workspace.report('Liquid could not read the Capabilities: $error');
    } finally {
      _loading = false;
    }
  }

  Future<void> _readNotes() async {
    final read = tree.value;
    try {
      final export = await api.capabilitiesExport();
      if (_disposed || read != tree.value || read == null) return;
      final own = {for (final skill in read.skills) skill.name};
      notes.value = SkillNotes.read([
        for (final skill in export.skills)
          if (own.contains(skill.name)) skill,
      ], read.clis);
    } on Object catch (error) {
      if (!_disposed) workspace.readFailed(error);
    }
  }

  String? get _first {
    final read = tree.value;
    if (read == null) return null;
    return read.instructions.firstOrNull?.id ??
        read.skills.firstOrNull?.id ??
        read.mcpServers.firstOrNull?.id ??
        read.sets.firstOrNull?.id;
  }

  CapabilityItem? find(String id) =>
      tree.value?.find(id) ??
      seams
          .hostOnly()
          .where((item) => item.id == id)
          .map(hostOnlyItem)
          .firstOrNull;

  bool _shows(String? id) =>
      id != null &&
      (find(id) != null ||
          tree.value?.setOf(id) != null ||
          tree.value?.cliOf(id) != null);

  void select(String id) {
    if (id != selected.value) {
      titleRefusal.value = null;
      asJson.value = null;
    }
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

  bool isOpen(String id, {bool folder = false}) =>
      folder ? !folded.value.contains(id) : expanded.value.contains(id);

  void toggle(String id, {bool? open, bool folder = false}) {
    final opening = open ?? !isOpen(id, folder: folder);
    final held = folder ? folded : expanded;
    held.value = opening == folder
        ? ({...held.value}..remove(id))
        : {...held.value, id};
  }

  Future<String?> create(Future<String> Function() make, String what) async {
    try {
      final id = await workspace.track(make());
      await load();
      return id;
    } on Object catch (error) {
      workspace.report('Liquid did not create this $what: $error');
      return null;
    }
  }

  Future<bool> change(Future<void> Function() write, String what) async {
    try {
      await workspace.track(write());
    } on Object catch (error) {
      workspace.report('Liquid did not $what: $error');
      return false;
    }
    await load();
    return true;
  }

  Future<void> newInstruction() async {
    final id = await create(api.capabilitiesNewInstruction, 'instruction');
    if (id == null) return;
    fresh = id;
    select(id);
  }

  Future<String?> newSkill(
    String name,
    String description, {
    bool byName = false,
  }) async {
    final id = await create(
      () => api.capabilitiesNewSkill(
        name: name,
        description: description,
        byName: byName,
      ),
      'skill',
    );
    if (id != null) select(id);
    return id;
  }

  Future<bool> setByName(String skill, bool byName) => change(
    () => api.capabilitiesSetByName(skill: skill, byName: byName),
    'change how this skill is used',
  );

  Future<String?> addFile(String skill, String path) async {
    final id = await create(
      () => api.capabilitiesAddSkillFile(skill: skill, path: path),
      'file',
    );
    if (id != null) select(id);
    return id;
  }

  Future<String?> newMcpServer(String name, {required bool url}) async {
    final id = await create(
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

  Future<void> renameAsked(String id, String name) =>
      change(() => api.capabilitiesRename(item: id, name: name), 'rename this');

  Future<void> delete(String id) =>
      remove(id, () => api.capabilitiesDelete(item: id));

  Future<void> remove(String id, Future<void> Function() write) {
    final order = tree.value?.order ?? const [];
    final open = selected.value;
    final gone = open == id || find(open ?? '')?.skill?.id == id;
    final at = order.indexOf(id);
    return change(() async {
      await write();
      if (gone) selected.value = at > 0 ? order[at - 1] : null;
    }, 'delete this');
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
    folded.dispose();
    notes.dispose();
    asJson.dispose();
    titleRefusal.dispose();
  }
}
