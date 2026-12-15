import 'dart:async';

import 'package:flutter/foundation.dart';

import '../rust/api/agents.dart';
import '../rust/api/details.dart';
import '../rust/api/session.dart';
import 'backend.dart';
import 'session_state.dart';

@immutable
class HostAgent {
  const HostAgent({required this.address, required this.agent});

  final String? address;
  final BridgeAgent agent;

  String get name => agent.name;

  String get title => agent.title;
}

const mentionPoll = Duration(seconds: 2);

typedef ComposeAttempt = ({int navigations, int left});

class AgentsState {
  AgentsState(this._state);

  final SessionState _state;

  final list = ValueNotifier<List<HostAgent>>(const []);
  final open = ValueNotifier<HostAgent?>(null);
  final changes = ValueNotifier<List<BridgeAgentChange>>(const []);
  final mentions = ValueNotifier<List<BridgeMention>>(const []);
  final composing = ValueNotifier(false);

  Timer? _poll;
  int _loads = 0;
  int _leftCompose = 0;

  bool get earlier {
    final agent = open.value?.agent;
    return agent != null && _state.session?.id != agent.thread;
  }

  Set<String> get threads => {
    for (final hosted in list.value) ...hosted.agent.threads,
  };

  HostAgent? ofThread(String? id, String? address) {
    for (final hosted in list.value) {
      if (hosted.address == address && hosted.agent.threads.contains(id)) {
        return hosted;
      }
    }
    return null;
  }

  HostAgent? named(String name, String? address) {
    for (final hosted in list.value) {
      if (hosted.address == address && hosted.name == name) return hosted;
    }
    return null;
  }

  Future<void> load() async {
    final loading = ++_loads;
    final found = <HostAgent>[];
    for (final address in _state.hostAddresses) {
      final host = _state.hostOf(address);
      if (host == null) continue;
      try {
        for (final agent in await host.agents()) {
          found.add(HostAgent(address: address, agent: agent));
        }
      } on Object catch (_) {}
    }
    if (loading != _loads) return;
    list.value = found;
    final shown = open.value;
    if (shown != null) {
      open.value = ofThread(_state.session?.id, _state.sessionAddress);
    }
  }

  Future<bool> show(HostAgent hosted, [String? thread]) async {
    composing.value = false;
    return _state.open(
      thread ?? hosted.agent.thread,
      address: hosted.address,
      root: hosted.agent.root,
    );
  }

  ({String thread, String? address, String root})? _back;
  String? _composeFrom;
  bool _creating = false;

  String? get composeFrom => _composeFrom;

  bool get creating => _creating;

  Future<void> compose() async {
    if (composing.value) return;
    final thread = _state.session?.id;
    final root = _state.sessionRoot;
    _composeFrom = thread;
    _back = thread == null || root == null
        ? null
        : (thread: thread, address: _state.sessionAddress, root: root);
    await _state.newSession();
    composing.value = true;
  }

  Future<void> leaveCompose() async {
    _leftCompose++;
    final back = _back;
    _back = null;
    composing.value = false;
    if (back != null) {
      await _state.open(back.thread, address: back.address, root: back.root);
    }
  }

  ComposeAttempt get composeAttempt =>
      (navigations: _state.navigations, left: _leftCompose);

  Future<bool> start(String request) async {
    final model = _state.model.value;
    if (model == null) {
      _state.notify(NoticeLevel.error, 'No model is available.');
      return false;
    }
    final attempt = composeAttempt;
    final mode = _state.permissions.value;
    final project = _state.startRoot.value != null;
    _creating = true;
    try {
      final target = await _state.newTarget();
      final BridgeAgent agent;
      try {
        final host = _state.hostOf(target.address);
        if (host == null) {
          throw StateError('Liquid is not connected to the agent host.');
        }
        agent = await host.agentStart(target.root, model, mode, request);
      } on Object {
        if (!project) await _state.discardFolder(target.root);
        rethrow;
      }
      bool owned() => attempt == composeAttempt;
      if (owned()) composing.value = false;
      await load();
      if (!owned()) return true;
      await show(HostAgent(address: target.address, agent: agent));
      return true;
    } on Object catch (error) {
      _state.notify(NoticeLevel.error, 'Could not start the agent: $error');
      return false;
    } finally {
      _creating = false;
    }
  }

  Future<void> attached(String thread, String? address) async {
    composing.value = false;
    _poll?.cancel();
    if (list.value.isEmpty) await load();
    if (_state.session?.id != thread || _state.sessionAddress != address) {
      return;
    }
    final hosted = ofThread(thread, address);
    open.value = hosted;
    changes.value = const [];
    mentions.value = const [];
    if (hosted != null) await readChanges();
    await readMentions();
  }

  void detached() {
    _poll?.cancel();
    open.value = null;
    changes.value = const [];
    mentions.value = const [];
  }

  Future<void> agentChanged() async {
    await load();
    await readChanges();
  }

  Future<void> turnEnded() async {
    if (open.value != null) {
      await load();
      await readChanges();
    }
  }

  Future<void> readChanges() async {
    final hosted = open.value;
    if (hosted == null) return;
    try {
      final read = await _host(hosted).agentChanges(hosted.agent.id);
      if (open.value?.agent.id == hosted.agent.id) changes.value = read;
    } on Object catch (error) {
      _state.notify(NoticeLevel.warning, 'Could not read the agent: $error');
    }
  }

  Future<void> readMentions() async {
    final thread = _state.session?.id;
    final host = _state.hostOf(_state.sessionAddress);
    if (thread == null || host == null) return;
    try {
      final read = await host.agentMentions(thread);
      if (_state.session?.id != thread) return;
      mentions.value = read;
      _poll?.cancel();
      if (read.any((mention) => !mention.answered)) {
        _poll = Timer(mentionPoll, () => unawaited(readMentions()));
      }
    } on Object catch (_) {
      if (_state.session?.id == thread &&
          mentions.value.any((m) => !m.answered)) {
        _poll?.cancel();
        _poll = Timer(mentionPoll, () => unawaited(readMentions()));
      }
    }
  }

  (HostAgent, String)? _mentioned(String text) {
    final match = RegExp(r'^@([a-z][a-z0-9-]*)\s+(\S[\s\S]*)$')
        .firstMatch(text);
    if (match == null) return null;
    final hosted = named(match.group(1)!, _state.sessionAddress);
    if (hosted == null || hosted.agent.threads.contains(_state.session?.id)) {
      return null;
    }
    return (hosted, match.group(2)!.trim());
  }

  bool isMention(String text) => _mentioned(text) != null;

  Future<bool> mention(String text) async {
    final found = _mentioned(text);
    final thread = _state.session?.id;
    final root = _state.sessionRoot;
    if (found == null || thread == null || root == null) return false;
    final (hosted, said) = found;
    try {
      await _host(hosted).agentMention(root, hosted.agent.id, thread, said);
      await readMentions();
      return true;
    } on Object catch (error) {
      _state.notify(
        NoticeLevel.error,
        'Could not send the message to ${hosted.name}: $error',
      );
      return false;
    }
  }

  Future<void> apply(BridgeAgentChange change) =>
      _change('apply the change', (host, id) => host.agentApply(id, change.id));

  Future<void> undo(BridgeAgentChange change) =>
      _change('undo the change', (host, id) => host.agentUndo(id, change.id));

  Future<void> rename(String name) => _change(
    'rename the agent',
    (host, id) => host.agentUpdate(id, rename: name),
  );

  Future<void> renameOf(HostAgent hosted, String title) => _changeOf(
    hosted,
    'rename the agent',
    (host, id) => host.agentUpdate(id, rename: title),
  );

  Future<void> setIconOf(HostAgent hosted, String icon) => _changeOf(
    hosted,
    'change the icon',
    (host, id) => host.agentUpdate(id, icon: icon),
  );

  Future<void> setModel(BridgeModelChoice model) => _change(
    'change the model',
    (host, id) => host.agentUpdate(id, model: model),
  );

  Future<void> setPermissions(BridgePermissions permissions) => _change(
    'change the permissions',
    (host, id) => host.agentUpdate(id, permissions: permissions),
  );

  Future<String?> instructions() async {
    final hosted = open.value;
    if (hosted == null) return null;
    try {
      return await _host(hosted).agentInstructions(hosted.agent.id);
    } on Object catch (error) {
      _state.notify(
        NoticeLevel.error,
        'Could not read the instructions: $error',
      );
      return null;
    }
  }

  Future<void> setInstructions(String text) => _change(
    'save the instructions',
    (host, id) => host.agentSetInstructions(id, text),
  );

  Future<BridgeAddedRoutine?> addRoutine(
    String title,
    String prompt,
    BridgeSchedule schedule,
  ) async {
    final hosted = open.value;
    if (hosted == null) return null;
    try {
      final added = await _host(hosted)
          .agentRoutineAdd(hosted.agent.id, title, prompt, schedule);
      await load();
      return added;
    } on Object catch (error) {
      _state.notify(NoticeLevel.error, 'Could not add the routine: $error');
      return null;
    }
  }

  Future<String?> remove(HostAgent hosted) async {
    try {
      final memory = await _host(hosted).agentRemove(hosted.agent.id);
      if (open.value?.agent.id == hosted.agent.id) await _state.newSession();
      await load();
      return memory;
    } on Object catch (error) {
      _state.notify(NoticeLevel.error, 'Could not remove the agent: $error');
      return null;
    }
  }

  Future<void> _change(
    String what,
    Future<Object?> Function(HostBackend host, String id) action,
  ) async {
    final hosted = open.value;
    if (hosted == null) return;
    await _changeOf(hosted, what, action);
  }

  Future<void> _changeOf(
    HostAgent hosted,
    String what,
    Future<Object?> Function(HostBackend host, String id) action,
  ) async {
    try {
      await action(_host(hosted), hosted.agent.id);
      await load();
      await readChanges();
    } on Object catch (error) {
      _state.notify(NoticeLevel.error, 'Could not $what: $error');
    }
  }

  HostBackend _host(HostAgent hosted) =>
      _state.hostOf(hosted.address) ??
      (throw StateError('Liquid is not connected to the agent host.'));

  void dispose() => _poll?.cancel();
}
