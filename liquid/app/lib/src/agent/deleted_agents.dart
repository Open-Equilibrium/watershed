import '../session/projects.dart';
import '../session/session_state.dart';

typedef _DeletedAgent = ({String title, String place});

typedef DeletedAgents = ({
  Map<(String, String), _DeletedAgent> current,
  Map<(String, String), _DeletedAgent> earlier,
});

DeletedAgents deletedAgents(SessionState state, List<HostThread> threads) {
  final current = <(String, String), _DeletedAgent>{};
  final earlier = <(String, String), _DeletedAgent>{};
  for (final listed in threads) {
    if (state.agents.agentOf(listed) case final agent?) {
      final host = state.hostNameOf(listed.address);
      (agent.current ? current : earlier)[(listed.environment, agent.id)] = (
        title: agent.title,
        place: state.isNoProject(listed)
            ? host
            : '${projectName(listed.root)} on $host',
      );
    }
  }
  return (current: current, earlier: earlier);
}

List<String> deleteWarnings(DeletedAgents agents, {required bool several}) {
  final (:current, :earlier) = agents;
  final all = {...earlier, ...current}.values;
  String named(Iterable<_DeletedAgent> agents) => [
    for (final (:title, :place) in agents)
      all.where((other) => other.title == title).length == 1
          ? title
          : '$title ($place)',
  ].join(', ');
  return [
    if (current.isNotEmpty)
      '${named(current.values)} '
          '${current.length == 1 ? 'continues in a new thread with its' : 'continue in new threads with their'} '
          'scheduled tasks managed by Liquid. Liquid does not move or recreate '
          'tasks created directly in T3 Code.',
    if (earlier.isNotEmpty)
      'Tasks created directly in T3 Code may still belong to '
          '${several ? 'earlier threads of ${named(earlier.values)}' : 'this thread'}. '
          'Liquid does not move or recreate them.',
  ];
}

bool coversDeleted(DeletedAgents told, DeletedAgents now) =>
    now.current.keys.every(told.current.containsKey) &&
    now.earlier.keys.every(told.earlier.containsKey);
