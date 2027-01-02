import 'dart:async';

import 'package:flutter/widgets.dart';

import '../rust/api/capabilities_area.dart';
import '../rust/api/replica.dart';
import '../rust/api/workspace.dart';
import '../session/agents_state.dart' show HostAgent;
import '../workspace/follow.dart';
import '../workspace/workspace_state.dart';
import 'catalog.dart';

export 'catalog.dart';

Widget? _noPart(String _) => null;

Widget? _noEditor(String _, String _, List<HostAgent> _) => null;

Widget? _nothing() => null;

List<String> _noHosts() => const [];

int _noChanges(String _) => 0;

Future<int?> _noThreads(String _) async => null;

const pendingProposals = 'configuration-proposals';
const changedOnHosts = 'changed-on-hosts';

class const CapabilitySeams({
  final Widget? Function(String itemId) hostPart = _noPart,
  final Widget? Function(String itemId) githubNotice = _noPart,
  final int Function(String itemId) changeCount = _noChanges,
  final Future<int?> Function(String setId) threadsWith = _noThreads,
  final Widget? Function() sidebarFoot = _nothing,
  final Widget? Function() firstOpen = _nothing,
  final Widget? Function(String codeId, String fileName, List<HostAgent> agents)
      codeEditor =
      _noEditor,
  final Widget? Function(String codeId) checkSlot = _noPart,
  final List<String> Function() hosts = _noHosts,
  final Widget? Function() hostLine = _nothing,
  final Widget Function(List<HostAgent> agents)? question,
  final Listenable? changes,
});

class CapabilitiesState(
  final LiquidWorkspace api,
  final WorkspaceState workspace, {
  final CapabilitySeams seams = const CapabilitySeams(),
}) {
  this {
    _changes = follow(
      api,
      const BridgeResource(kind: .capabilities),
    ).listen((_) => unawaited(load()), onError: workspace.readFailed);
  }

  final tree = ValueNotifier<BridgeCapabilityTree?>(null);
  final selected = ValueNotifier<String?>(null);
  final notes = ValueNotifier(const SkillNotes());
  final expanded = ValueNotifier<Set<String>>(const {});
  final folded = ValueNotifier<Set<String>>(const {});
  final asJson = ValueNotifier<String?>(null);
  final titleRefusal = ValueNotifier<({String item, String text})?>(null);
  String? fresh;
  VoidCallback? show;
  String? _before;

  late final StreamSubscription<BridgeChange> _changes;
  bool _loading = false;
  bool _again = false;
  bool _disposed = false;

  void statusNotice(String text, {VoidCallback? open}) =>
      workspace.notify?.call(.info, text, open: open);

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
    if (read == null) return;
    if (read.clis.isEmpty) {
      notes.value = const SkillNotes(namedBy: {});
      return;
    }
    try {
      final export = await api.capabilitiesExport();
      if (_disposed || read != tree.value) return;
      final own = {for (final skill in read.skills) skill.name};
      notes.value = .read([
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

  CapabilityItem? find(String id) => tree.value?.find(id);

  bool _shows(String? id) =>
      id != null &&
      (id == pendingProposals ||
          id == changedOnHosts && seams.question != null ||
          find(id) != null ||
          tree.value?.setOf(id) != null ||
          tree.value?.cliOf(id) != null);

  void review() {
    if (selected.value != changedOnHosts) _before = selected.value;
    selected.value = changedOnHosts;
    show?.call();
  }

  void reviewed() {
    if (selected.value != changedOnHosts) return;
    selected.value = _shows(_before) ? _before : _first;
  }

  void select(String id) {
    if (id != selected.value) {
      titleRefusal.value = null;
      asJson.value = null;
    }
    final skill = switch (find(id)) {
      null || CapabilityItem(kind: .skill) => null,
      CapabilityItem(:final liquid?) => liquidId(liquid.name),
      final item => item.skill?.id,
    };
    if (skill != null) expanded.value = {...expanded.value, skill};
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

  Future<String> create(Future<String> make) async {
    final id = await workspace.track(make);
    await load();
    return id;
  }

  Future<String> made(Future<String> make) async {
    final id = await create(make);
    if (!_disposed) select(id);
    return id;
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
    try {
      final id = await create(api.capabilitiesNewInstruction());
      fresh = id;
      select(id);
    } on Object catch (error) {
      workspace.report('Liquid did not create this instruction: $error');
    }
  }

  Future<String> newSkill(
    String name,
    String description, {
    bool byName = false,
  }) => made(
    api.capabilitiesNewSkill(
      name: name,
      description: description,
      byName: byName,
    ),
  );

  Future<bool> setByName(String skill, bool byName) => change(
    () => api.capabilitiesSetByName(skill: skill, byName: byName),
    'change how this skill is used',
  );

  Future<void> addFile(String skill, String path) =>
      made(api.capabilitiesAddSkillFile(skill: skill, path: path));

  Future<void> newMcpServer(String name, {required bool url}) =>
      made(api.capabilitiesNewMcpServer(name: name, url: url));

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

  Future<bool> setDescription(String skill, String description) => change(
    () =>
        api.capabilitiesSetDescription(skill: skill, description: description),
    'save the description',
  );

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
