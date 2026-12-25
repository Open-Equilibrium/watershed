import 'dart:async';

import '../rust/api/agents.dart';
import '../rust/api/automation.dart';
import '../rust/api/hosts.dart';
import '../rust/api/role.dart';
import '../rust/api/session.dart';
import '../session/agents_state.dart';
import '../session/model_favorites.dart';
import '../session/projects.dart';
import '../session/session_state.dart';
import 'host_names.dart';
import 'row_agents.dart';

typedef AssignHost = ({
  String environment,
  String name,
  String shown,
  bool local,
});

typedef AssignProject = ({String root, String name});

typedef HostChoices = ({
  List<AssignProject> projects,
  List<BridgeProvider> providers,
  List<BridgeModelFavorite> favorites,
  BridgeModelChoice? model,
});

const canEditRole = '00000000000000000000000000000002';

const noModel = BridgeModelChoice(
  instance: '',
  model: '',
  optionIds: [],
  values: [],
  toggleIds: [],
);

const HostChoices noChoices = (
  projects: [],
  providers: [],
  favorites: [],
  model: null,
);

bool _onlyReads(BridgeRoleSetup role) => role.grants.every(
  (grant) =>
      !grant.allows.propose &&
      !grant.allows.apply &&
      !grant.allows.approve &&
      !grant.allows.manage,
);

({String text, bool warns}) hostSees(
  String host,
  BridgeRoleSetup? role,
  String? area,
) {
  final reads = role != null && _onlyReads(role);
  final can = '$host and everyone who controls it can';
  final where = area ?? 'your whole Workspace';
  return reads && area != null
      ? (text: '$can see what this agent reads in $area.', warns: false)
      : (
          text:
              '$can read ${reads ? '' : 'and change '}$where while this '
              'access lasts.',
          warns: true,
        );
}

String? withoutCalls(String host, BridgeHostAccess? access) => switch (access) {
  .ready => null,
  .noLiq => 'Update Meta-Harness on $host to give its agents access.',
  .refused =>
    '$host uses the identity of another agent host, so its agents get no '
        'access.',
  null => 'Liquid has not reached $host yet.',
};

BridgeAssign assignNewThread(
  AssignHost? host,
  HostChoices choices,
  String? area,
  String task, {
  bool askAccess = false,
  bool together = false,
}) {
  final project = choices.projects.firstOrNull;
  final local = host?.local ?? true;
  final access = local && !askAccess;
  return BridgeAssign(
    host: host?.environment ?? '',
    hostName: host?.name ?? '',
    thread: BridgeNewThread(
      root: project?.root ?? '',
      project: project?.name ?? '',
      model: choices.model ?? noModel,
      permissions: .supervised,
      role: access ? canEditRole : null,
      area: access ? area : null,
      askAccess: local && askAccess,
      together: together,
    ),
    task: task,
  );
}

extension AssignChoices on RowAgents {
  List<AssignHost> get hosts => [
    for (final address in session.hostAddresses)
      if (session.environmentOf(address) case final environment?
          when connected(environment))
        (
          environment: environment,
          name: session.hostNameOf(address),
          shown: address == null
              ? session.hostNameOf(null)
              : workspace.hostShown(
                  environment,
                  session.hostNameOf(address),
                  address: address,
                ),
          local: address == null,
        ),
  ];

  List<(AssignHost, BridgeAgent)> get persistent => [
    for (final host in hosts)
      for (final hosted in session.agents.list.value)
        if (session.environmentOf(hosted.address) == host.environment)
          (host, hosted.agent),
  ];

  HostAgent? hosted(BridgeAssign assign) => assign.agent == null
      ? null
      : session.agents.list.value
            .where(
              (hosted) =>
                  hosted.agent.id == assign.agent!.id &&
                  session.environmentOf(hosted.address) == assign.host,
            )
            .firstOrNull;

  void show(HostAgent hosted) {
    session.revealThread?.call();
    unawaited(session.agents.show(hosted));
  }

  Future<HostChoices> choicesOn(AssignHost at) async {
    final host = session.hostIn(at.environment)?.host;
    if (host == null) return noChoices;
    Future<List<T>> listed<T>(Future<List<T>> read) =>
        read.onError((_, _) => const []);
    final projects = listed(host.hostProjects());
    final providers = await listed(host.providers());
    final known = {
      if (at.local)
        for (final root in session.projects.roots.value)
          root: projectName(root),
      for (final project in await projects) project.root: project.title,
    };
    return (
      projects: [
        for (final MapEntry(key: root, value: name) in known.entries)
          (root: root, name: name),
      ],
      providers: providers,
      favorites: await listed(host.favorites()),
      model: session.startModel(providers),
    );
  }

  Future<List<BridgeModelFavorite>?> star(
    String environment,
    BridgeModelFavorite model,
  ) => session.attempt(() async {
    final host = session.hostIn(environment)!.host;
    final next = toggleModelFavorite(await host.favorites(), model);
    await host.setFavorites(next);
    return next;
  }, 'save the favorite models');
}
