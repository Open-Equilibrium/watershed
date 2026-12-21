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

class AgentsState {
  AgentsState(this._state);

  final SessionState _state;

  final list = ValueNotifier<List<HostAgent>>(const []);
  final composing = ValueNotifier(false);

  late final ValueListenable<HostAgent?> open = _OpenAgent(this);

  ValueNotifier<List<BridgeAgentChange>> get changes => _state.thread.changes;

  ValueNotifier<List<BridgeMention>> get mentions => _state.thread.mentions;

  int _loads = 0;

  bool get earlier {
    final agent = open.value?.agent;
    return agent != null && _state.thread.key.thread != agent.thread;
  }

  Set<String> get threads => {
    for (final hosted in list.value) ...hosted.agent.threads,
  };

  HostAgent? _find(String? address, bool Function(BridgeAgent agent) match) =>
      list.value
          .where((hosted) => hosted.address == address && match(hosted.agent))
          .firstOrNull;

  HostAgent? ofThread(String? id, String? address) =>
      _find(address, (agent) => agent.threads.contains(id));

  HostAgent? hostedOf(ThreadSession thread) =>
      ofThread(thread.key.thread, thread.address);

  HostAgent? named(String name, String? address) =>
      _find(address, (agent) => agent.name == name);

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
  }

  Future<void> show(HostAgent hosted, [String? thread]) => _state.openThread(
    thread ?? hosted.agent.thread,
    address: hosted.address,
    root: hosted.agent.root,
  );

  ({String thread, String? address, String root})? _back;
  String? _composeFrom;
  bool _creating = false;

  String? get composeFrom => _composeFrom;

  bool get creating => _creating;

  void compose() {
    if (composing.value) return;
    final thread = _state.thread.session?.id;
    final root = _state.thread.root;
    _composeFrom = thread;
    _back = thread == null || root == null
        ? null
        : (thread: thread, address: _state.thread.address, root: root);
    _state.newSession(agent: true);
    composing.value = true;
  }

  Future<void> leaveCompose() async {
    final back = _back;
    _back = null;
    composing.value = false;
    if (back != null) {
      await _state.openThread(
        back.thread,
        address: back.address,
        root: back.root,
      );
    }
  }

  Future<bool> start(String request) async {
    final draft = _state.thread;
    final model = draft.model.value;
    if (model == null) {
      _state.notify(NoticeLevel.error, 'No model is available.');
      return false;
    }
    final mode = draft.permissions.value;
    final project = draft.startRoot.value != null;
    draft.newAgent = true;
    draft.sessionTitle.value = 'New agent';
    composing.value = false;
    draft.starting.value = true;
    _creating = true;
    try {
      final host = _state.hostOf(draft.startHostAddress);
      if (host == null) {
        throw StateError('Liquid is not connected to the agent host.');
      }
      final listed = draft.startAttempted
          ? await _listedAgent(host, draft.key.thread)
          : null;
      final BridgeAgent agent;
      if (listed != null) {
        agent = listed;
      } else {
        final target = await _state.newTarget(draft);
        draft.startAttempted = true;
        try {
          agent = await host.agentStart(
            target.root,
            model,
            mode,
            request,
            thread: draft.key.thread,
          );
        } on Object {
          if (!project) await _state.discardFolder(target.root);
          rethrow;
        }
      }
      _state.markStarted(draft);
      await load();
      if (identical(_state.thread, draft)) {
        await show(HostAgent(address: draft.startHostAddress, agent: agent));
      }
      if (listed == null) return true;
      _state.notify(
        NoticeLevel.info,
        'This agent was already created. Check it before you send again.',
      );
      return false;
    } on Object catch (error) {
      _state.notify(NoticeLevel.error, 'Could not start the agent: $error');
      return false;
    } finally {
      draft.starting.value = false;
      _creating = false;
    }
  }

  Future<BridgeAgent?> _listedAgent(HostBackend host, String thread) async =>
      (await host.agents())
          .where((agent) => agent.threads.contains(thread))
          .firstOrNull;

  Future<void> agentChanged() async {
    final thread = _state.thread;
    await load();
    await thread.readAgentChanges();
  }

  Future<void> turnEnded() async {
    final thread = _state.thread;
    if (hostedOf(thread) == null) return;
    await load();
    await thread.readAgentChanges();
  }

  Future<bool> mention(String text) async {
    final found = _mentioned(text);
    final thread = _state.thread;
    final id = thread.session?.id;
    final root = thread.root;
    if (found == null || id == null || root == null) return false;
    final (hosted, said) = found;
    return _state.act(() async {
      await hostFor(hosted).agentMention(root, hosted.agent.id, id, said);
      await thread.readAgentMentions();
    }, 'send the message to ${hosted.name}');
  }

  (HostAgent, String)? _mentioned(String text) {
    final match = RegExp(r'^@([a-z][a-z0-9-]*)\s+(\S[\s\S]*)$')
        .firstMatch(text);
    if (match == null) return null;
    final hosted = named(match.group(1)!, _state.thread.address);
    if (hosted == null ||
        hosted.agent.threads.contains(_state.thread.session?.id)) {
      return null;
    }
    return (hosted, match.group(2)!.trim());
  }

  bool isMention(String text) => _mentioned(text) != null;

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

  Future<String?> instructions(HostAgent hosted) => _state.attempt(
    () => hostFor(hosted).agentInstructions(hosted.agent.id),
    'read the instructions',
  );

  Future<void> setInstructions(HostAgent hosted, String text) => _changeOf(
    hosted,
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
    return _state.attempt(() async {
      final added = await hostFor(hosted)
          .agentRoutineAdd(hosted.agent.id, title, prompt, schedule);
      await load();
      return added;
    }, 'add the routine');
  }

  Future<void> remove(HostAgent hosted) async {
    if (open.value?.agent.id == hosted.agent.id) _state.newSession();
    await _state.act(() async {
      final memory = await hostFor(hosted).agentRemove(hosted.agent.id);
      await load();
      _state.notify(
        NoticeLevel.info,
        'Removed ${hosted.name}; its memory stays in $memory.',
      );
    }, 'remove the agent');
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
    final thread = _state.thread;
    await _state.act(() async {
      await action(hostFor(hosted), hosted.agent.id);
      await load();
      await thread.readAgentChanges();
    }, what);
  }

  HostBackend hostFor(HostAgent hosted) =>
      _state.hostOf(hosted.address) ??
      (throw StateError('Liquid is not connected to the agent host.'));
}

final class _OpenAgent implements ValueListenable<HostAgent?> {
  _OpenAgent(this._agents)
    : _changes = Listenable.merge([_agents.list, _agents._state.current]);

  final AgentsState _agents;
  final Listenable _changes;

  @override
  HostAgent? get value => _agents.hostedOf(_agents._state.thread);

  @override
  void addListener(VoidCallback listener) => _changes.addListener(listener);

  @override
  void removeListener(VoidCallback listener) =>
      _changes.removeListener(listener);
}
