import 'dart:async';

import 'package:flutter/widgets.dart';

import '../rust/api/git.dart';
import '../rust/api/scheduled_tasks.dart';
import '../rust/api/session.dart';
import '../agent_hosts/agent_hosts.dart';
import 'model_favorites.dart';
import 'scheduled_tasks.dart';
import 'session_state.dart';

enum TaskPlace { newWorktree, checkout, worktree }

typedef TaskSetupChanges = ({
  String? project,
  BridgeTaskDestination? destination,
  BridgeTaskWorkspace? workspace,
  BridgeModelChoice? model,
  BridgePermissions? permissions,
});

class TaskSetupDraft extends ChangeNotifier {
  TaskSetupDraft(this._state, this.hosts, this._on, {BridgeScheduledTask? task})
    : _saved = task?.setup,
      _thread = task?.thread {
    if (_saved case final saved?) {
      _projectId = saved.project;
      _destination = saved.destination;
      _model = saved.model;
      _permissions = saved.permissions;
      final workspace = saved.workspace;
      _base = workspace.base;
      _fromOrigin = workspace.fromOrigin;
      path.text = workspace.path ?? '';
      _place = workspace.base != null
          ? TaskPlace.newWorktree
          : workspace.path != null
          ? TaskPlace.worktree
          : TaskPlace.checkout;
    }
    unawaited(load());
  }

  final SessionState _state;
  final List<HostTasks> hosts;
  final BridgeTaskSetup? _saved;
  final String? _thread;
  HostTasks _on;

  List<BridgeTaskProject>? _projects;
  List<BridgeProvider> _offered = const [];
  List<BridgeModelFavorite> _favorites = const [];
  List<BridgeRef> _refs = const [];
  String? _problem;
  String? _projectId;
  var _destination = BridgeTaskDestination.newThread;
  var _place = TaskPlace.newWorktree;
  String? _base;
  var _fromOrigin = true;
  final path = TextEditingController();
  BridgeModelChoice? _model;
  BridgePermissions? _permissions;
  var _modelPicked = false;
  var _placePicked = false;
  var _reads = 0;
  var _disposed = false;

  bool get isNew => _saved == null;
  HostTasks get on => _on;
  List<BridgeTaskProject>? get projects => _projects;
  String? get problem => _problem;
  BridgeTaskDestination get destination => _destination;
  TaskPlace get place => _place;
  String? get base => _base;
  bool get fromOrigin => _fromOrigin;
  List<BridgeRef> get refs => _refs;
  List<BridgeModelFavorite> get favorites => _favorites;
  BridgeModelChoice? get model => _model;
  BridgePermissions get permissions =>
      _permissions ?? _state.defaultPermissionsFor(project?.root);

  BridgeTaskProject? get project =>
      _projects?.where((project) => project.id == _projectId).firstOrNull;

  List<BridgeProvider> get providers {
    final off = project?.switchedOff ?? const [];
    return [
      for (final provider in _offered)
        if (!off.contains(provider.instance)) provider,
    ];
  }

  bool get _moved => _projectId != _saved?.project;

  bool get usesThread =>
      _thread != null &&
      _destination != BridgeTaskDestination.newThread &&
      !_moved;

  String hostName(HostTasks host) => _state.hostNameOf(host.address);

  void _changed() {
    if (!_disposed) notifyListeners();
  }

  Future<void> load() async {
    final host = _on.host;
    final read = ++_reads;
    bool stale() => _disposed || read != _reads;
    _problem = null;
    _changed();
    try {
      final projects = await host.taskProjects();
      final offered = await host.providers();
      final favorites = await host.favorites();
      if (stale()) return;
      _projects = projects;
      _offered = offered;
      _favorites = favorites;
    } on Object catch (error) {
      if (stale()) return;
      _problem = messageOf(error);
      _changed();
      return;
    }
    _projectId ??= _firstProject()?.id;
    await _projectShown();
  }

  BridgeTaskProject? _firstProject() {
    final started = _state.startHostAddress == _on.address
        ? _state.startRoot.value
        : null;
    return _projects!.where((project) => project.root == started).firstOrNull ??
        _projects!.firstOrNull;
  }

  Future<void> _projectShown() async {
    final off = project?.switchedOff.contains(_model?.instance) ?? false;
    if ((isNew && !_modelPicked) || (_moved && off)) {
      _model = _state.startModel(providers);
    }
    _refs = const [];
    _changed();
    final root = project?.root;
    if (root == null) return;
    final read = _reads;
    List<BridgeRef> refs;
    try {
      refs = (await _on.host.listedGit(root).refs('', limit: 200)).refs;
    } on Object {
      refs = const [];
    }
    if (_disposed || read != _reads || project?.root != root) return;
    _refs = refs;
    if (refs.isEmpty) {
      if (_moved && !_placePicked) _place = TaskPlace.checkout;
    } else {
      if (isNew && !_placePicked) _place = TaskPlace.newWorktree;
      _base ??= _firstBase(refs);
    }
    _changed();
  }

  static String _firstBase(List<BridgeRef> refs) {
    BridgeRef? named(String name) =>
        refs.where((ref) => ref.name == name).firstOrNull;
    final found =
        refs.where((ref) => ref.default_).firstOrNull ??
        named('main') ??
        named('master') ??
        refs.first;
    return found.name;
  }

  void _leaveThread(VoidCallback change) {
    final before = usesThread;
    change();
    if (before &&
        !usesThread &&
        !_placePicked &&
        _place == TaskPlace.checkout) {
      _place = TaskPlace.newWorktree;
      _fromOrigin = true;
    }
    _changed();
  }

  void chooseHost(HostTasks host) {
    if (identical(host, _on)) return;
    _on = host;
    _projects = null;
    _projectId = null;
    _base = null;
    _offered = const [];
    _model = null;
    _modelPicked = false;
    _refs = const [];
    unawaited(load());
  }

  void chooseProject(BridgeTaskProject project) {
    if (project.id == _projectId) return;
    _leaveThread(() {
      _projectId = project.id;
      _base = null;
    });
    unawaited(_projectShown());
  }

  void chooseDestination(BridgeTaskDestination destination) =>
      _leaveThread(() => _destination = destination);

  void choosePlace(TaskPlace place) {
    _place = place;
    _placePicked = true;
    _changed();
  }

  void chooseBase(String base) {
    _base = base;
    _changed();
  }

  void toggleFromOrigin() {
    _fromOrigin = !_fromOrigin;
    _changed();
  }

  void chooseModel(BridgeModelChoice model) {
    _model = model;
    _modelPicked = true;
    _changed();
  }

  void choosePermissions(BridgePermissions permissions) {
    _permissions = permissions;
    _changed();
  }

  void toggleFavorite(BridgeModelFavorite model) {
    _favorites = toggleModelFavorite(_favorites, model);
    _changed();
    unawaited(
      _state.act(
        () => _on.host.setFavorites(_favorites),
        'save the favorite models',
      ),
    );
  }

  String? get missing {
    if (_projectId == null) return 'Choose a project.';
    if (usesThread) return null;
    if (_model == null) return 'Choose a model.';
    return switch (_place) {
      TaskPlace.newWorktree when _base == null => 'Choose a base branch.',
      TaskPlace.worktree when path.text.trim().isEmpty =>
        'Enter the path of the checkout to run in.',
      _ => null,
    };
  }

  TaskSetupChanges get changes {
    final saved = _saved;
    final bound = usesThread;
    final workspace = switch (_place) {
      TaskPlace.newWorktree => BridgeTaskWorkspace(
        base: _base,
        fromOrigin: _fromOrigin,
      ),
      TaskPlace.checkout => const BridgeTaskWorkspace(fromOrigin: false),
      TaskPlace.worktree => BridgeTaskWorkspace(
        fromOrigin: false,
        path: path.text.trim(),
      ),
    };
    T? changed<T>(T? now, T? before) => now == before ? null : now;
    return (
      project: changed(_projectId, saved?.project),
      destination: changed(_destination, saved?.destination),
      workspace: bound ? null : changed(workspace, saved?.workspace),
      model: bound ? null : changed(_model, saved?.model),
      permissions: bound ? null : changed(permissions, saved?.permissions),
    );
  }

  @override
  void dispose() {
    _disposed = true;
    path.dispose();
    super.dispose();
  }
}
