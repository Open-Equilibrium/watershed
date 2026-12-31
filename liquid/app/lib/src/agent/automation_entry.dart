import 'package:flutter/widgets.dart';

import '../format.dart';
import '../rust/api/agents.dart';
import '../rust/api/automation.dart';
import '../rust/api/database.dart';
import '../rust/api/scheduled_tasks.dart';
import '../session/agents_state.dart';
import '../session/arrived_routines.dart';
import '../session/scheduled_tasks.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../workspace/automation_editor.dart'
    show attentionText, ranAt, runResult;
import '../workspace/automations.dart';
import '../workspace/lookup.dart';
import '../workspace/template_parts.dart' show missingText;
import '../workspace/workspace_state.dart';
import 'card_automations.dart';
import 'restricted_automations.dart';

enum AutomationSection(final String title) {
  needsYou('Needs you'),
  on('On'),
  off('Off'),
}

typedef Facet = ({String kind, Object of, String label});

class const AutomationEntry({
  required final Object identity,
  required final String id,
  required final String name,
  required final String does,
  required final IconData icon,
  required final String starts,
  final String? next,
  required final String runsOn,
  required final String run,
  final String? ran,
  required final bool on,
  final bool failed = false,
  final bool needsYou = false,
  final String? staysOff,
  required final Set<Facet> facets,
  final BridgeWorkspaceAutomation? rule,
  final HostTasks? host,
  final BridgeScheduledTask? task,
  final HostAgent? agent,
  final RoutineLimit? limit,
  final bool waits = false,
}) {
  AutomationSection get section => needsYou
      ? .needsYou
      : on
      ? .on
      : .off;

  bool matches(String typed) => [
    name,
    does,
    starts,
    ?next,
    runsOn,
  ].join('\n').toLowerCase().contains(typed);

  String get spoken => [
    name,
    if (limit != null) 'Liquid can only switch it off or delete it',
    does,
    starts,
    ?next,
    'Runs on $runsOn',
    run,
    ?ran,
  ].join(', ');
}

const _done = {
  BridgeStepKind.set_: 'sets a field',
  BridgeStepKind.change: 'changes values',
  BridgeStepKind.addRow: 'adds a row',
  BridgeStepKind.changeRows: 'changes rows',
  BridgeStepKind.createPage: 'creates a Page',
  BridgeStepKind.notify: 'shows a notification',
  BridgeStepKind.fill: 'fills in fields with AI',
};

AutomationEntry ruleEntry(
  WorkspaceState state,
  BridgeWorkspaceAutomation rule,
  BridgeDatabase? database,
) {
  final BridgeAutomationSetup(:trigger, :steps) = rule.setup;
  final waiting = state.starts.value.where(
    (start) => start.row?.automation == rule.id && start.state != .canceled,
  );
  final refused = waiting.where((start) => start.state == .refused).firstOrNull;
  final off = !rule.on_ ? rule.attention : null;
  final failed =
      off == null &&
      (refused != null || waiting.isEmpty && rule.last?.stopped != null);
  final [run, ...more] = off != null
      ? ['Switched itself off', attentionText(off)]
      : refused != null
      ? ['Failed', ?refused.refused]
      : waiting.isNotEmpty
      ? ['Queued', plural(waiting.length, 'row')]
      : runResult(rule.last);
  final does = [
    for (final step in steps)
      _done[step.kind] ??
          'assigns to ${step.assign?.agent?.name ?? 'a thread'}',
  ];
  return AutomationEntry(
    identity: rule.id,
    id: rule.id,
    name: titled(rule.setup.name),
    does: capitalized(does.isEmpty ? 'does nothing yet' : does.join(', ')),
    icon: trigger?.kind == .clicked
        ? LucideIcons.mousePointerClick
        : LucideIcons.table,
    starts: capitalized(whenText(state, trigger, database)),
    next: trigger == null ? null : 'in ${tableName(state, trigger.table)}',
    runsOn: 'Liquid',
    run: run,
    ran: more.firstOrNull,
    on: rule.on_,
    failed: failed,
    needsYou: off != null || rule.on_ && failed,
    staysOff: rule.missing.isEmpty
        ? null
        : 'Choose ${missingText(rule.missing)} before you switch this on',
    facets: {
      (kind: 'Starts', of: 'table', label: 'In a Table'),
      (kind: 'Runs on', of: 'liquid', label: 'Liquid'),
      for (final table in {
        ?trigger?.table,
        for (final step in steps) ?step.table,
      })
        (kind: 'Table', of: table, label: tableName(state, table)),
      for (final step in steps)
        if (step.assign?.agent case final agent?)
          (kind: 'Agent', of: agent.id, label: agent.name),
    },
    rule: rule,
  );
}

AutomationEntry _hostEntry(
  SessionState state,
  HostTasks host,
  BridgeScheduledTask? scheduled, [
  BridgeWaitingRoutine? waiting,
]) {
  final arrived = waiting?.arrived;
  final task = arrived?.routine ?? scheduled!.automation;
  final agent = state.agents.on(
    host.host,
    (known) => waiting == null
        ? known.threads.contains(scheduled!.thread)
        : known.id == waiting.agent,
  );
  final runsOn = state.hostNameOf(host.address);
  final limit = scheduled == null
      ? null
      : RoutineLimit.of(agent, () => host.accessTo(task));
  final failed = task.lastRun == .failed;
  final waits = arrived?.waits ?? false;
  final webhook = task.schedule.kind == .webhook;
  String ran(String word) => switch (task.lastRunMs) {
    final at? => ranAt(word, at),
    null => word,
  };
  final listed = state.listedThread(scheduled?.thread ?? '', host.host);
  return AutomationEntry(
    identity: (host.address, task.identity),
    id: task.id,
    name: task.title,
    does: switch ((agent, listed)) {
      (final agent?, _) => 'Asks ${agent.title}',
      (_, final listed?) => 'Continues “${listed.thread.title}”',
      _ => 'Starts a thread',
    },
    icon: webhook ? LucideIcons.webhook : LucideIcons.calendarClock,
    starts: scheduleLabel(task.schedule),
    next: task.enabled ? nextLine(task, .now()) : task.blockedByPolicy,
    runsOn: runsOn,
    run: switch (task.lastRun) {
      _ when waits => 'Off until you start it',
      _ when arrived != null => 'Off',
      .never => 'Never run',
      .queued => 'Queued',
      .running => 'Running',
      .succeeded => ran('Succeeded'),
      .failed => ran('Failed'),
    },
    ran: switch (arrived) {
      null => scheduled?.failure,
      BridgeArrivedRoutine(came: true) => 'Came with a move',
      _ => 'Paused by a move',
    },
    on: task.enabled,
    failed: failed,
    needsYou: waits || failed && (task.enabled || task.schedule.kind == .once),
    staysOff: limit?.refused,
    facets: {
      webhook
          ? (kind: 'Starts', of: 'webhook', label: 'On a webhook')
          : (kind: 'Starts', of: 'time', label: 'At a time'),
      (kind: 'Runs on', of: host.host, label: runsOn),
      if (agent != null)
        (kind: 'Agent', of: agent.agent.id, label: agent.title),
    },
    host: host,
    task: scheduled,
    agent: agent,
    limit: limit,
    waits: arrived != null,
  );
}

List<AutomationEntry> _onHost(SessionState state, HostTasks host) {
  final tasks = {
    for (final task in host.tasks ?? const <BridgeScheduledTask>[])
      task.automation.identity: task,
  };
  return [
    for (final waiting in host.waiting)
      _hostEntry(
        state,
        host,
        tasks.remove(waiting.arrived.routine.identity),
        waiting,
      ),
    for (final task in tasks.values) _hostEntry(state, host, task),
  ];
}

List<AutomationEntry> automationEntries(
  WorkspaceState? workspace,
  SessionState? state, [
  Map<String, BridgeDatabase> databases = const {},
]) => [
  if (workspace != null)
    for (final rule in workspace.automations.value)
      if (rule.template == null)
        ruleEntry(workspace, rule, databases[rule.setup.trigger?.table]),
  if (state != null)
    for (final host in state.scheduledTasks.hosts) ..._onHost(state, host),
];
