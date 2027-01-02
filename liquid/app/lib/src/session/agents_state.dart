import 'dart:async';

import 'package:flutter/foundation.dart';

import '../rust/api/agents.dart';
import '../rust/api/details.dart';
import '../rust/api/session.dart';
import '../rust/api/thread_tools.dart';
import '../rust/third_party/meta_harness_core.dart';
import 'arrived_routines.dart';
import 'backend.dart';
import 'host_answers.dart';
import 'outgoing_message.dart';
import 'session_state.dart';

@immutable
class const HostAgent({
  required final HostBackend host,
  required final String? address,
  required final BridgeAgent agent,
}) {
  String get name => agent.name;

  String get title => agent.title;

  bool get restricted => agent.permissions != .fullAccess;

  ReviewedAgent get reviewed => (host: host, address: address, id: agent.id);
}

typedef ReviewedAgent = ({HostBackend host, String? address, String id});

typedef _Listed = ({List<BridgeAgent> agents, Set<String> threads});

const mentionPoll = Duration(seconds: 2);

class AgentsState(final SessionState _state) {
  late final ValueNotifier<List<HostAgent>> list =
      _state.main?.agents.list ?? ValueNotifier(const []);
  final composing = ValueNotifier(false);

  late final ValueNotifier<Set<ThreadKey>> switchNoticesClosed =
      _state.main?.agents.switchNoticesClosed ?? ValueNotifier(const {});

  void closeSwitchNotice() => switchNoticesClosed.value = {
    ...switchNoticesClosed.value,
    _state.thread.key,
  };

  late final ValueListenable<HostAgent?> open = _OpenAgent(this);

  ValueNotifier<List<BridgeAgentChange>> get changes => _state.thread.changes;

  ValueNotifier<List<BridgeMention>> get mentions => _state.thread.mentions;

  bool get earlier {
    final agent = open.value?.agent;
    return agent != null && _state.thread.key.thread != agent.thread;
  }

  final _listed = <String, _Listed>{};
  late final _told = HostAnswers<List<BridgeAgent>>(_state.hostOf);

  bool ownsThread(HostThread listed) =>
      _listed[listed.environment]?.threads.contains(listed.thread.id) ?? false;

  List<BridgeAgent>? listedOn(String environment) => switch (_state.main) {
    final main? => main.agents.listedOn(environment),
    null => _listed[environment]?.agents,
  };

  HostAgent? on(HostBackend? host, bool Function(BridgeAgent agent) match) =>
      list.value
          .where(
            (hosted) => identical(hosted.host, host) && match(hosted.agent),
          )
          .firstOrNull;

  HostAgent? hostedOf(ThreadSession thread) =>
      on(thread.host, (agent) => agent.threads.contains(thread.key.thread));

  BridgeThreadAgent? agentOf(HostThread listed) =>
      (_state.threadIn(listed.environment, listed.thread.id) ?? listed)
          .thread
          .agent;

  String? movingWith(HostThread listed) => switch (agentOf(listed)) {
    BridgeThreadAgent(:final title, current: true) => title,
    _ => null,
  };

  bool movedWith(ThreadSession thread) => switch (thread.listed?.thread.agent) {
    final agent? => agent.current || hostedOf(thread) == null,
    null => false,
  };

  ReviewedAgent? reviewedIn(ThreadSession thread) {
    if (hostedOf(thread) case final hosted?) return hosted.reviewed;
    return switch (thread.listed) {
      HostThread(
        :final host,
        :final address,
        thread: BridgeThreadSummary(:final agent?),
      ) =>
        (host: host, address: address, id: agent.id),
      _ => null,
    };
  }

  HostThread? before(HostAgent hosted, String? thread) {
    final threads = hosted.agent.threads;
    final at = threads.indexWhere((id) => id == thread);
    return at < 0 || at + 1 >= threads.length
        ? null
        : _state.listedThread(threads[at + 1], hosted.host);
  }

  bool isOpen(HostAgent hosted) =>
      open.value?.agent.id == hosted.agent.id &&
      identical(open.value?.host, hosted.host);

  Future<void> load() async {
    if (_state.main case final main?) return main.agents.load();
    await Future.wait(_state.hostAddresses.map(loadOf));
    _show();
  }

  Future<void> loadOf(String? address) async {
    if (_state.main case final main?) return main.agents.loadOf(address);
    await _told.ask(
      address,
      (host) async {
        try {
          return await host.agents();
        } on Object catch (_) {
          return null;
        }
      },
      (agents) {
        _listed[_state.environmentOf(address)!] = (
          agents: agents,
          threads: {for (final agent in agents) ...agent.threads},
        );
      },
    );
    _show();
  }

  void _show() => list.value = [
    for (final address in _state.hostAddresses)
      if (_state.hostOf(address) case final host?)
        for (final agent
            in _told.now(address) ??
                listedOn(_state.environmentOf(address)!) ??
                const <BridgeAgent>[])
          HostAgent(host: host, address: address, agent: agent),
  ];

  Future<void> show(HostAgent hosted, [String? thread]) => _state.openThread(
    thread ?? hosted.agent.thread,
    host: hosted.host,
    address: hosted.address,
    root: hosted.agent.root,
  );

  ThreadKey? _back;
  bool _creating = false;

  bool get creating => _creating;

  void compose() {
    if (_state.main case final main?) {
      main.showThread?.call();
      return main.agents.compose();
    }
    if (composing.value) return;
    _back = _state.thread.key;
    _state.newSession(agent: true);
    composing.value = true;
    final drafts = _state.composerDrafts;
    if (drafts.waiting.firstOrNull case final message?) drafts.recover(message);
  }

  Future<void> leaveCompose() async {
    final back = _back;
    _back = null;
    composing.value = false;
    if (back == null || _state.showDraft(back)) return;
    if (back.environment case final environment?) {
      await _state.openSource(back.thread, environment: environment);
    }
  }

  Future<bool> start(
    ThreadSession draft,
    String request, {
    OutgoingMessage? message,
  }) async {
    final model = draft.model.value;
    if (model == null) {
      _state.notify(.error, 'No model is available.');
      return false;
    }
    final project = draft.startRoot.value != null;
    draft.sessionTitle.value = 'New agent';
    draft.starting.value = true;
    _creating = true;
    try {
      final host = draft.hostToStart(draft.startHostAddress);
      final drafts = _state.composerDrafts;
      final choice = draft.tools.given.choice;
      BridgeAgent? listed;
      if (message != null && message.creation != null) {
        try {
          listed = await _listedAgent(host, draft.key.thread);
        } on Object {
          _state.notify(
            .warning,
            'Liquid could not check whether the agent was created. Try again when the host is available.',
          );
          return false;
        }
        drafts.checkedCreation(message.creation!.at, listed: listed != null);
        if (listed == null) {
          message.unknown = false;
        } else if (!message.unknown) {
          message.id = null;
        }
      }
      final BridgeAgent agent;
      if (listed != null) {
        agent = listed;
      } else {
        final target = await _state.newTarget(draft);
        _state.rekeyDraft(draft, _state.environmentOf(draft.startHostAddress));
        try {
          if (message != null) {
            await draft.beforeDispatch(message, agentSet: choice);
            message.unknown = true;
          }
          if (identical(_state.thread, draft)) composing.value = false;
          agent = await host.agentStart(
            target.root,
            model,
            .fullAccess,
            request,
            thread: draft.key.thread,
            choice: choice,
          );
        } on Object {
          if (!project) await _state.discardFolder(target.root);
          rethrow;
        }
      }
      if (message != null) {
        drafts.setCreation(message, null);
        if (listed == null || message.unknown) drafts.finished(message, true);
      }
      _state.markStarted(draft);
      unawaited(_state.loadThreadsOf(draft.startHostAddress));
      await loadOf(draft.startHostAddress);
      if (identical(_state.thread, draft)) {
        await show(
          HostAgent(host: host, address: draft.startHostAddress, agent: agent),
        );
      }
      if (listed == null) return true;
      _state.notify(
        .info,
        'This agent was already created. Check it before you send again.',
      );
      return false;
    } on Object catch (error) {
      _state.notify(.error, 'Could not start the agent: $error');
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

  Future<void> agentChanged(String? address) async {
    final threads = [for (final state in _state.together) state.thread];
    await loadOf(address);
    await Future.wait([
      for (final thread in threads) ...[
        thread.readAgentChanges(),
        thread.readArrivedRoutines(),
      ],
    ]);
  }

  Future<void> turnEnded() async {
    final thread = _state.thread;
    if (hostedOf(thread) == null) return;
    await loadOf(thread.address);
    await thread.readAgentChanges();
  }

  Future<bool> mention(ThreadSession thread, OutgoingMessage message) async {
    final session = thread.session;
    final root = thread.root;
    if (session == null || root == null) return false;
    final hosted = on(thread.host, (agent) => agent.id == message.recipient);
    if (hosted == null || hosted.agent.threads.contains(session.id)) {
      _state.notify(
        .warning,
        'The original agent is no longer available. Edit your message to choose another recipient.',
      );
      return false;
    }
    return _state.act(() async {
      try {
        await hosted.host.agentMention(
          root,
          hosted.agent.id,
          session.id,
          _body(message.prompt),
        );
      } on Object catch (error) {
        if (session.outcomeUnknown(error)) message.unknown = true;
        rethrow;
      }
    }, 'send the message to ${hosted.name}');
  }

  String _body(String text) =>
      text.substring(text.indexOf(RegExp(r'\s|$'))).trim();

  HostAgent? mentioned(ThreadSession thread, String text) =>
      _body(text).isEmpty ? null : addressed(thread, text);

  HostAgent? addressed(ThreadSession thread, String text) {
    final id = thread.session?.id;
    final name = RegExp(r'^@([a-z][a-z0-9-]*)\s').firstMatch(text)?[1];
    if (name == null || id == null) return null;
    final hosted = on(thread.host, (agent) => agent.name == name);
    return hosted == null || hosted.agent.threads.contains(id) ? null : hosted;
  }

  Future<void> goOnWithout(HostAgent hosted, String host, String job) =>
      _state.act(() async {
        try {
          await hosted.host.agentGoOnWithout(hosted.agent.id, job);
        } finally {
          await loadOf(hosted.address);
        }
      }, 'go on without $host');

  Future<void> apply(HostAgent hosted, BridgeAgentChange change) => _changeOf(
    hosted.reviewed,
    'apply the change',
    (host, id) => host.agentApply(id, change.id),
  );

  Future<void> undo(ReviewedAgent agent, BridgeAgentChange change) => _changeOf(
    agent,
    'undo the change',
    (host, id) => host.agentUndo(id, change.id),
  );

  Future<void> update(
    HostAgent hosted,
    String what, {
    String? rename,
    String? icon,
    BridgeModelChoice? model,
    BridgeSetChoice? choice,
  }) => _changeOf(
    hosted.reviewed,
    what,
    (host, id) => host.agentUpdate(
      id,
      rename: rename,
      icon: icon,
      model: model,
      choice: choice,
    ),
  );

  Future<String?> instructions(HostAgent hosted) => _state.attempt(
    () => hosted.host.agentInstructions(hosted.agent.id),
    'read the instructions',
  );

  Future<void> setInstructions(
    HostAgent hosted,
    String before,
    String text,
  ) async {
    final HostAgent(:host, :agent) = hosted;
    await host.agentSetInstructions(agent.id, before, text);
    unawaited(
      _changeOf(hosted.reviewed, 'read the agents', (_, _) async => null),
    );
  }

  Future<BridgeAddedRoutine?> addRoutine(
    HostAgent hosted,
    String id,
    String title,
    String prompt,
    BridgeSchedule schedule,
    Delivery delivery,
  ) => _state.attempt(() async {
    final added = await hosted.host.agentRoutineAdd(
      hosted.agent.id,
      id,
      title,
      prompt,
      schedule,
      delivery,
    );
    await loadOf(hosted.address);
    return added;
  }, 'add the Automation');

  Future<void> onSameRoutine(
    ThreadSession thread,
    BridgeAutomation task,
    Future<void> Function() run,
  ) async {
    if (thread.automations.value.any((now) => now.identity == task.identity)) {
      return run();
    }
    _state.scheduledTasks.tellChanged(task);
  }

  Future<void> deleteRoutine(HostAgent hosted, BridgeAutomation task) =>
      _state.scheduledTasks.change(
        hosted.host,
        task,
        () => hosted.host.deleteScheduledTask(task),
        'delete the Automation',
      );

  Future<void> remove(HostAgent hosted) async {
    if (_state.main case final main?) return main.agents.remove(hosted);
    if (isOpen(hosted)) _state.newSession();
    await _state.act(() async {
      final memory = await hosted.host.agentRemove(hosted.agent.id);
      await loadOf(hosted.address);
      _state.notify(
        .info,
        'Removed ${hosted.name}; its memory stays in $memory.',
      );
    }, 'remove the agent');
  }

  Future<void> _changeOf(
    ReviewedAgent agent,
    String what,
    Future<Object?> Function(HostBackend host, String id) action,
  ) async {
    final thread = _state.thread;
    await _state.act(() async {
      await action(agent.host, agent.id);
      await loadOf(agent.address);
      await Future.wait([
        for (final view in _state.viewsOf(thread)) view.readAgentChanges(),
      ]);
    }, what);
  }
}

final class _OpenAgent(final AgentsState _agents)
    implements ValueListenable<HostAgent?> {
  this : _changes = .merge([_agents.list, _agents._state.current]);

  final Listenable _changes;

  @override
  HostAgent? get value => _agents.hostedOf(_agents._state.thread);

  @override
  void addListener(VoidCallback listener) => _changes.addListener(listener);

  @override
  void removeListener(VoidCallback listener) =>
      _changes.removeListener(listener);
}
