import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../menu.dart';
import '../owned_subtree.dart';
import '../rust/api/details.dart';
import '../rust/api/scheduled_tasks.dart';
import '../session/agents_state.dart';
import '../session/scheduled_tasks.dart';
import '../session/session_state.dart';
import '../session/task_setup.dart';
import '../settings/host_settings_pane.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/confirm_danger.dart';
import 'card_automations.dart';
import 'routine_dialog.dart';
import 'webhook_deliveries.dart';
import 'webhook_fields.dart';

class ScheduledTasksPane extends StatefulWidget {
  const ScheduledTasksPane({
    super.key,
    required this.state,
    required this.onLeave,
  });

  final SessionState state;
  final VoidCallback onLeave;

  @override
  State<ScheduledTasksPane> createState() => _ScheduledTasksPaneState();
}

class _ScheduledTasksPaneState extends State<ScheduledTasksPane> {
  late final _tasks = ScheduledTasks(widget.state);

  SessionState get _state => widget.state;

  TaskAsked? _asked;
  var _askedGone = false;

  @override
  void initState() {
    super.initState();
    _asked = _state.taskAsked.value;
    _state.taskAsked.value = null;
    if (_asked != null) _tasks.addListener(_openAsked);
  }

  void _openAsked() {
    final asked = _asked;
    final on = _tasks.hosts
        .where((host) => host.address == asked?.address)
        .firstOrNull;
    final tasks = on?.tasks;
    if (asked == null || on == null || tasks == null) return;
    _asked = null;
    final task = tasks
        .where((task) => task.automation.id == asked.task)
        .firstOrNull;
    if (task == null) {
      setState(() => _askedGone = true);
    } else if (ModalRoute.of(context)?.isCurrent ?? true) {
      unawaited(_editTask(context, _state, _tasks, on, task));
    }
  }

  @override
  void dispose() {
    _tasks.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: Listenable.merge([_tasks, _state.agents.list]),
    builder: (context, _) {
      final hosts = _tasks.hosts;
      final agents = _state.agents.list.value;
      final several = hosts.length + _tasks.unconnected.length > 1;
      return SettingsPane(
        title: 'Scheduled tasks',
        children: [
          if (_askedGone) _note('Task unavailable. This task was deleted.'),
          if (hosts.isNotEmpty) _newTask(agents, several: several),
          for (final on in hosts) ...[
            if (several) SettingsSectionTitle(_state.hostNameOf(on.address)),
            ..._host(on),
          ],
          if (_tasks.unconnected case final away when away.isNotEmpty)
            _note('Not connected: ${away.map(_state.hostNameOf).join(', ')}'),
        ],
      );
    },
  );

  Widget _note(String text) => Padding(
    padding: const EdgeInsets.symmetric(vertical: WsMetrics.space3),
    child: Text(text, style: compactStyle(context.ws.textMuted)),
  );

  Widget _newTask(List<HostAgent> agents, {required bool several}) =>
      MenuButton<HostAgent?>(
        onSelected: (hosted) => unawaited(
          hosted == null
              ? _addTask()
              : showAddRoutine(context, _state.agents, hosted),
        ),
        entries: (choose) => [
          MenuRow(label: 'For a project…', onTap: () => choose(null)),
          const MenuHeading('For a persistent agent'),
          for (final hosted in agents)
            MenuRow(
              label: hosted.title,
              detail: several ? _state.hostNameOf(hosted.address) : null,
              onTap: () => choose(hosted),
            ),
        ],
        trigger: (open) => SecondaryButton(
          label: 'New task',
          onPressed: () =>
              agents.isEmpty ? unawaited(_addTask()) : open?.call(),
        ),
      );

  Future<void> _addTask() {
    final hosts = _tasks.hosts;
    final on = hosts.firstWhere(
      (host) => host.address == _state.startHostAddress,
      orElse: () => hosts.first,
    );
    late final TaskSetupDraft setup;
    return showOwnedDialog<void>(
      context: context,
      builder: (_) => RoutineDialog(
        title: 'New task',
        action: 'Create task',
        setup: () => setup = TaskSetupDraft(_state, hosts, on),
        save: (id, task) => _tasks.add(setup.on, id, task),
      ),
    );
  }

  List<Widget> _host(HostTasks on) {
    if (on.problem case final problem?) {
      return [
        WarningNotice('Could not load scheduled tasks: $problem', danger: true),
        GhostButton(label: 'Try again', onPressed: () => _tasks.retry(on)),
      ];
    }
    return switch (on.tasks) {
      null => [_note('Loading scheduled tasks…')],
      [] => [
        _note(
          'No scheduled tasks yet. A task runs a prompt on a schedule. Create '
          'one here, or ask an agent in a thread for one.',
        ),
      ],
      final tasks => [
        for (final task in tasks)
          _TaskRow(
            key: ValueKey(task.automation.id),
            state: _state,
            tasks: _tasks,
            on: on,
            task: task,
            onLeave: widget.onLeave,
          ),
      ],
    };
  }
}

Future<void> _editTask(
  BuildContext context,
  SessionState state,
  ScheduledTasks tasks,
  HostTasks on,
  BridgeScheduledTask task,
) {
  final id = task.automation.id;
  return showOwnedDialog<void>(
    context: context,
    builder: (_) => RoutineDialog(
      title: 'Edit task',
      action: 'Save',
      task: task,
      setup: task.setup == null || _agentOf(state, on, task) != null
          ? null
          : () => TaskSetupDraft(state, tasks.hosts, on, task: task),
      address: _onWebhook(task)
          ? SavedWebhookAddress(
              read: () => on.host.taskWebhook(id),
              rotate: () => tasks.renewWebhook(on, id),
            )
          : null,
      save: (id, edit) => tasks.edit(on, id, edit),
    ),
  );
}

HostAgent? _agentOf(
  SessionState state,
  HostTasks on,
  BridgeScheduledTask task,
) => state.agents.on(on.host, (agent) => agent.threads.contains(task.thread));

bool _onWebhook(BridgeScheduledTask task) =>
    task.automation.schedule.kind == BridgeScheduleKind.webhook;

enum _Act { run, deliveries, edit, delete }

class _TaskRow extends StatelessWidget {
  const _TaskRow({
    super.key,
    required this.state,
    required this.tasks,
    required this.on,
    required this.task,
    required this.onLeave,
  });

  final SessionState state;
  final ScheduledTasks tasks;
  final HostTasks on;
  final BridgeScheduledTask task;
  final VoidCallback onLeave;

  BridgeAutomation get _automation => task.automation;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final faint = smallStyle(ws.textMuted);
    return Padding(
      padding: const EdgeInsets.symmetric(vertical: WsMetrics.space3),
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        spacing: WsMetrics.space3,
        children: [
          Expanded(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              spacing: WsMetrics.space1,
              children: [
                Text(
                  _automation.title,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: uiStyle(ws.text, WsMetrics.fwMedium),
                ),
                Text(
                  task.prompt,
                  maxLines: 2,
                  overflow: TextOverflow.ellipsis,
                  style: faint,
                ),
                Wrap(
                  spacing: WsMetrics.space3,
                  crossAxisAlignment: WrapCrossAlignment.center,
                  children: [
                    Text(
                      automationLine(_automation, DateTime.now()),
                      style: faint,
                    ),
                    Text(
                      _statusName(_automation.lastRun),
                      style: smallStyle(
                        automationColor(ws, _automation.lastRun),
                      ),
                    ),
                    ?_thread(),
                  ],
                ),
                if (task.failure case final failure?)
                  Text(failure, style: smallStyle(ws.danger)),
              ],
            ),
          ),
          Semantics(
            label: _automation.enabled
                ? 'Pause ${_automation.title}'
                : 'Resume ${_automation.title}',
            child: Switch(
              value: _automation.enabled,
              onChanged: (enabled) => unawaited(
                tasks.setEnabled(on, _automation.id, enabled: enabled),
              ),
            ),
          ),
          _menu(context),
        ],
      ),
    );
  }

  Widget? _thread() {
    final id = task.thread;
    if (id == null) return null;
    final agent = _agentOf(state, on, task);
    final listed = state.listedThread(id, on.host);
    final root = agent?.agent.root ?? listed?.root;
    if (root == null) return null;
    return GhostButton(
      label: agent?.title ?? listed!.thread.title,
      onPressed: () {
        onLeave();
        unawaited(
          state.openThread(id, host: on.host, address: on.address, root: root),
        );
      },
    );
  }

  Widget _menu(BuildContext context) => MenuButton<Object>(
    icon: LucideIcons.ellipsis,
    tooltip: 'Actions',
    semanticsLabel: 'Actions for ${_automation.title}',
    end: true,
    onSelected: (choice) => switch (choice) {
      final BridgeDelivery delivery => unawaited(
        tasks.setDelivery(on, _automation.id, delivery),
      ),
      _Act.run => unawaited(tasks.run(on, _automation.id)),
      _Act.edit => unawaited(_editTask(context, state, tasks, on, task)),
      _Act.deliveries => unawaited(_deliveries(context)),
      _ => unawaited(_delete(context)),
    },
    entries: (choose) => [
      MenuRow(label: 'Edit', onTap: () => choose(_Act.edit)),
      if (_onWebhook(task))
        MenuRow(label: 'Deliveries', onTap: () => choose(_Act.deliveries))
      else
        MenuRow(
          label: 'Run now',
          disabledReason: _automation.lastRun == BridgeRunStatus.running
              ? 'Already running'
              : null,
          onTap: () => choose(_Act.run),
        ),
      if (_automation.delivery case final delivery?) ...[
        const MenuHeading('Delivery'),
        for (final (choice, name, meaning) in deliveryChoices)
          MenuRow(
            label: name,
            description: meaning,
            wrap: true,
            checked: choice == delivery,
            onTap: () => choose(choice),
          ),
      ],
      const MenuDivider(),
      MenuRow(label: 'Delete', danger: true, onTap: () => choose(_Act.delete)),
    ],
  );

  Future<void> _deliveries(BuildContext context) => showOwnedDialog<void>(
    context: context,
    builder: (_) => WebhookDeliveriesDialog(
      host: on.host,
      task: _automation.id,
      title: _automation.title,
    ),
  );

  Future<void> _delete(BuildContext context) async {
    final confirmed = await confirmDanger(
      context,
      title: 'Delete "${_automation.title}"?',
      action: 'Delete',
      text: 'This cannot be undone.',
    );
    if (confirmed) await tasks.delete(on, _automation.id);
  }

  static String _statusName(BridgeRunStatus status) => switch (status) {
    BridgeRunStatus.never => 'Never run',
    BridgeRunStatus.queued => 'Queued',
    BridgeRunStatus.running => 'Running',
    BridgeRunStatus.succeeded => 'Succeeded',
    BridgeRunStatus.failed => 'Failed',
  };
}
