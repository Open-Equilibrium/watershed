import 'package:flutter/foundation.dart' show setEquals;

import '../session/projects.dart';
import '../session/session_state.dart';

typedef _DeletedAgent = ({String title, String host, String? project});

typedef DeletedAgents = ({
  Map<(String, String), _DeletedAgent> current,
  Map<(String, String), _DeletedAgent> earlier,
});

DeletedAgents deletedAgents(SessionState state, List<HostThread> threads) {
  final current = <(String, String), _DeletedAgent>{};
  final earlier = <(String, String), _DeletedAgent>{};
  for (final listed in threads) {
    if (state.agents.agentOf(listed) case final agent?) {
      (agent.current ? current : earlier)[(listed.environment, agent.id)] = (
        title: agent.title,
        host: state.hostNameOf(listed.address),
        project: state.isNoProject(listed) ? null : projectName(listed.root),
      );
    }
  }
  return (current: current, earlier: earlier);
}

const _staysInT3 =
    'Liquid does not move or recreate tasks created directly in T3 Code.';

String? _toldApart(_DeletedAgent agent, Iterable<_DeletedAgent> all) {
  final (:title, :host, :project) = agent;
  final same = [...all.where((other) => other.title == title)];
  bool differ(Object? Function(_DeletedAgent) by) =>
      {...same.map(by)}.length == same.length;
  if (same.length == 1) return title;
  if (differ((other) => other.host)) return '$title on $host';
  if (project == null) return null;
  if (differ((other) => other.project)) return '$title in $project';
  return differ((other) => (other.project, other.host))
      ? '$title in $project on $host'
      : null;
}

String _named(
  Iterable<_DeletedAgent> agents,
  Iterable<_DeletedAgent> all, {
  Set<String> others = const {},
}) {
  final alike = <String, int>{};
  final names = <({String text, int count})>[];
  for (final agent in agents) {
    if (_toldApart(agent, all) case final name?) {
      names.add((text: name, count: 1));
    } else {
      alike.update(agent.title, (count) => count + 1, ifAbsent: () => 1);
    }
  }
  names.insertAll(0, [
    for (final MapEntry(key: title, value: count) in alike.entries)
      (
        text: count == 1
            ? '${others.contains(title) ? 'another' : 'one'} agent named $title'
            : '$count ${others.contains(title) ? 'other ' : ''}agents named $title',
        count: count,
      ),
  ]);
  if (names.length > 3) {
    final more = names.skip(2).fold(0, (sum, name) => sum + name.count);
    names.replaceRange(2, names.length, [
      (text: '$more more agents', count: more),
    ]);
  }
  final last = names.removeLast().text;
  return names.isEmpty
      ? last
      : '${names.map((name) => name.text).join(', ')} and $last';
}

String? bulkDeleteWarning(DeletedAgents agents) {
  final (:current, :earlier) = agents;
  final all = {...earlier, ...current}.values;
  final others = {for (final agent in current.values) agent.title}.difference({
    for (final MapEntry(:key, :value) in earlier.entries)
      if (current.containsKey(key)) value.title,
  });
  final left = earlier.isEmpty
      ? null
      : 'earlier threads of ${_named(earlier.values, all, others: others)}';
  if (current.isEmpty) {
    return left == null
        ? null
        : 'This includes $left. Tasks created directly in T3 Code may still '
              'belong to them. Liquid does not move or recreate them.';
  }
  final one = current.length == 1;
  final names = _named(current.values, all);
  final threads = 'the current ${one ? 'thread' : 'threads'}';
  final included = left == null
      ? '$threads of $names'
      : setEquals({...current.keys}, {...earlier.keys})
      ? '$threads and earlier threads of $names'
      : '$threads of $names and $left';
  final apart = current.values.every((agent) => _toldApart(agent, all) != null);
  final who = left != null && apart
      ? names
      : left == null
      ? one
            ? 'It'
            : 'They'
      : one
      ? 'The agent whose current thread is deleted'
      : 'The agents whose current threads are deleted';
  final goesOn = one
      ? 'continues in a new thread with its'
      : 'continue in new threads with their';
  return 'This includes $included. $who $goesOn scheduled tasks managed by '
      'Liquid. $_staysInT3';
}

List<String> threadDeleteWarnings(DeletedAgents agents) => [
  for (final (:title, host: _, project: _) in agents.current.values)
    '$title continues in a new thread with its scheduled tasks managed '
        'by Liquid. $_staysInT3',
  if (agents.earlier.isNotEmpty)
    'Tasks created directly in T3 Code may still belong to this thread. '
        'Liquid does not move or recreate them.',
];

bool coversDeleted(DeletedAgents told, DeletedAgents now) =>
    now.current.keys.every(told.current.containsKey) &&
    now.earlier.keys.every(told.earlier.containsKey);
