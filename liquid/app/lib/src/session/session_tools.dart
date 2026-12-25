part of 'session_state.dart';

const _notOpen = 'This thread is no longer open.';

typedef ToolsPick = ({BridgeSetChoice choice, BridgeToolChanges changes});

typedef _HostSets = ({
  String? address,
  BridgeHostSets? sets,
  String? workspace,
});

BridgeSetChoice choiceOfSet(String? id) =>
    id == null ? noSet : BridgeSetChoice(kind: .oneSet, id: id);

BridgeHostSet? setNamed(BridgeHostSets sets, String? id) =>
    sets.sets.where((set) => set.id == id).firstOrNull;

class ThreadTools(final ThreadSession _thread) extends ChangeNotifier {
  _HostSets? _found;
  int _reads = 0;
  List<Object?> _told = const [];
  BridgeThreadTools? _reported;
  ToolsPick _picked = (choice: defaultSet, changes: noToolChanges);
  ToolsPick? _wanted;
  Map<String, bool> _turned = {};
  Future<bool>? _changing;
  List<BridgeInstructionSource> _instructions = const [];

  SessionState get _state => _thread._state;

  String? get _address =>
      _thread.draft ? _thread.startHostAddress : _thread.address;

  bool get _tide => _thread.builtIn || _thread.sessionBuiltIn.value;

  bool get _forAgent =>
      _thread.newAgent ||
      (_state.agents.composing.value && identical(_state.thread, _thread));

  BridgeHostSets? get sets {
    final found = _found;
    return _tide || found == null || found.address != _address
        ? null
        : found.sets;
  }

  String? get followedWorkspace => sets == null ? null : _found?.workspace;

  List<BridgeInstructionSource> get instructions =>
      sets == null ? const [] : _instructions;

  bool get adjustable => !_forAgent && shown?.kind != .custom;

  bool get _working =>
      _thread.starting.value ||
      _thread.status.value != RunStatus.idle ||
      _thread.activity.value.background.isNotEmpty ||
      _thread.turns.value.any(
        (turn) => turn.status == .queued && turn.queued == null,
      );

  bool get held =>
      !_working && _thread.turns.value.any((turn) => turn.queued != null);

  bool get closed => _working || held || reachesLost;

  bool get reachesLost => _reported?.reachesLost ?? false;

  BridgeThreadTools? get shown {
    final sets = this.sets;
    if (sets == null) return null;
    if (_wanted case final wanted?) return _resolve(sets, wanted);
    if (_reported case final reported?) return reported;
    return _thread.draft || _thread.startAttempted
        ? _resolve(sets, _picked)
        : null;
  }

  ToolsPick get given {
    if (_tide) return (choice: noSet, changes: noToolChanges);
    if (_wanted == null &&
        _reported == null &&
        _picked.choice.kind == .defaultSet) {
      return _picked;
    }
    return switch (shown ?? _reported) {
      final shown? => (
        choice: choiceOfSet(shown.setId),
        changes: shown.changes,
      ),
      null => (choice: defaultSet, changes: noToolChanges),
    };
  }

  BridgeThreadTools _resolve(BridgeHostSets sets, ToolsPick pick) {
    final set = setNamed(
      sets,
      pick.choice.kind == .defaultSet ? sets.defaultSet : pick.choice.id,
    );
    return BridgeThreadTools(
      kind: set == null ? .noSet : .oneSet,
      setId: set?.id,
      changes: _forAgent ? noToolChanges : _ownOf(set, pick.changes),
      pending: false,
    );
  }

  BridgeToolChanges _ownOf(BridgeHostSet? set, BridgeToolChanges changes) {
    List<BridgeToolSwitch> own(
      List<BridgeToolSwitch> switches,
      List<String>? named,
    ) => [
      for (final tool in switches)
        if (tool.enabled != (named?.contains(tool.name) ?? false)) tool,
    ];
    final skills = own(changes.skills, set?.skills);
    final servers = own(changes.servers, set?.servers);
    return skills.isEmpty && servers.isEmpty
        ? noToolChanges
        : BridgeToolChanges(skills: skills, servers: servers);
  }

  Future<void> read() async {
    final address = _address;
    final host = _thread.viewHost;
    if (host == null || _tide) return;
    final reading = ++_reads;
    try {
      final held = await host.capabilitiesSets();
      if (_thread._left ||
          reading != _reads ||
          !identical(host, _thread.viewHost)) {
        return;
      }
      if (_found != null && _found!.address != address) {
        _picked = (choice: defaultSet, changes: noToolChanges);
      }
      _found = (address: address, sets: held.sets, workspace: held.workspace);
      _changed();
    } on Object catch (error) {
      if (_thread._left || reading != _reads) return;
      _state.notify(.warning, 'Could not read the capability sets: $error');
    }
  }

  void restore(BridgeSnapshot snapshot) {
    _instructions = snapshot.instructions;
    if (_wanted == null) _reported = snapshot.tools;
    _changed();
  }

  Future<bool> pick(String? set) =>
      _change((choice: choiceOfSet(set), changes: noToolChanges));

  Future<bool> reset() {
    for (final tool in shown?.changes.servers ?? const <BridgeToolSwitch>[]) {
      if (!tool.enabled) _turned[tool.name] = true;
    }
    return pick(shown?.setId);
  }

  Future<bool> turn(String name, {required bool server, required bool on}) {
    final (sets, shown) = (this.sets, this.shown);
    if (sets == null || shown == null) return Future.value(false);
    if (server) _turned[name] = on;
    final BridgeToolChanges(:skills, :servers) = shown.changes;
    List<BridgeToolSwitch> turned(List<BridgeToolSwitch> changes) => [
      for (final change in changes)
        if (change.name != name) change,
      BridgeToolSwitch(name: name, enabled: on),
    ];
    return _change((
      choice: choiceOfSet(shown.setId),
      changes: _ownOf(
        setNamed(sets, shown.setId),
        BridgeToolChanges(
          skills: server ? skills : turned(skills),
          servers: server ? turned(servers) : servers,
        ),
      ),
    ));
  }

  Future<bool> settled() => _changing ?? Future.value(true);

  Future<bool> _change(ToolsPick next) {
    if (_thread.draft && !_thread._left && !_thread.starting.value) {
      _picked = next;
      _turned = {};
      _changed();
      return Future.value(true);
    }
    _wanted = next;
    _changed();
    return _changing ??= _send();
  }

  Future<bool> _send() async {
    var sent = true;
    while (_wanted != null) {
      final next = _wanted!;
      final turned = [
        for (final MapEntry(:key, :value) in _turned.entries)
          BridgeToolSwitch(name: key, enabled: value),
      ];
      _turned = {};
      sent = await _state.act(() async {
        final session = _thread._session;
        if (session == null) throw StateError(_notOpen);
        await session.setTools(next.choice, next.changes, turned);
      }, 'change the capability set');
      final sets = _found?.sets;
      if (sent && sets != null) {
        final reported = _resolve(sets, next);
        for (final ThreadSession(:tools) in _state.viewsOf(_thread)) {
          tools._reported = reported;
          if (!identical(tools, this)) tools._changed();
        }
      }
      if (next == _wanted) _wanted = null;
    }
    _changing = null;
    _changed();
    return sent;
  }

  void _changed() {
    notifyListeners();
    if (!identical(_state.thread, _thread)) return;
    final offered = _offered;
    if (listEquals(offered, _told)) return;
    _told = offered;
    _state.toolsChanged.value++;
  }

  List<Object?> get _offered {
    final (:choice, :changes) = given;
    final sets = this.sets;
    final set = sets == null ? null : setNamed(sets, shown?.setId);
    return [
      _thread.session,
      choice,
      ...changes.skills,
      null,
      ...changes.servers,
      null,
      ...?set?.skills,
      null,
      ...?set?.servers,
    ];
  }
}
