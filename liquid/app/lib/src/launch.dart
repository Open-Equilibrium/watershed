import 'dart:async';
import 'dart:io';
import 'dart:math';

import 'package:flutter/foundation.dart';

import 'agent/chat_settings.dart';
import 'agent_hosts/agent_hosts.dart';
import 'rust/api/capabilities.dart';
import 'rust/api/github.dart';
import 'rust/api/replica.dart';
import 'settings_file.dart';
import 'rust/api/session.dart';
import 'rust/api/thread_tools.dart';
import 'session/backend.dart';
import 'session/other_git_hosts.dart';
import 'session/private_text.dart';
import 'session/projects.dart';
import 'session/session_state.dart';
import 'session/sidebar_settings.dart';
import 'session/thread_folders.dart';
import 'workspace/workspace_state.dart';
import 'workspace/workspaces.dart';

class Launch {
  const Launch(this.state, {this.problem});

  final SessionState state;
  final String? problem;
}

String? launchProject(Map<String, String> environment) {
  final project = environment['LIQUID_PROJECT'];
  if (project == null || !Directory(project).existsSync()) return null;
  return Directory(project).absolute.path;
}

Launch launchFromEnvironment(
  Map<String, String> environment, {
  String? startAddress,
  ProjectList? projects,
  ChatSettingsController? chatSettings,
  OtherGitHosts? otherGitHosts,
  SidebarSettingsController? sidebar,
  PrivateText? privateText,
}) {
  final named = environment['LIQUID_PROJECT'];
  final first = launchProject(environment);
  final home = environment['HOME'];
  return Launch(
    SessionState(
      null,
      startsOn: startAddress,
      projects: projects ?? ProjectList(first: first),
      privateText: privateText,
      chatSettings: chatSettings,
      otherGitHosts: otherGitHosts,
      sidebar: sidebar,
      folders: home == null
          ? null
          : ThreadFolders('$home/Library/Application Support/Liquid/Threads'),
    ),
    problem: named != null && first == null
        ? 'LIQUID_PROJECT names no directory: $named'
        : null,
  );
}

Duration retryDelay(int failureCount, double random) {
  final ceiling = min(300000, 1000 * pow(2, min(failureCount + 1, 30)).toInt());
  return Duration(milliseconds: (ceiling / 2 + ceiling / 2 * random).round());
}

const _stableAfter = Duration(seconds: 30);

class RustAgentHostLinks implements AgentHostLinks {
  RustAgentHostLinks(
    this._state,
    Map<String, String> environment, {
    Future<HostBackend> Function(String? address)? open,
    Future<String> Function(HostBackend host)? machineOf,
    Random? random,
    DateTime Function()? clock,
  }) : _environment = environment,
       _open =
           open ??
           ((address) => _connect(address, environment['META_HARNESS_HOME'])),
       _machineOf = machineOf ?? ((host) => host.environmentMachine()),
       _random = random ?? Random(),
       _clock = clock ?? DateTime.now {
    _state.onHostLost = _retryLater;
    _state.openHost = _open;
  }

  final SessionState _state;
  final Map<String, String> _environment;
  final Future<HostBackend> Function(String? address) _open;
  final Future<String> Function(HostBackend host) _machineOf;
  final Random _random;
  final DateTime Function() _clock;

  final _attempts = <String?, Completer<void>>{};
  final _retries = <String?, Timer>{};
  final _failures = <String?, int>{};
  final _connectedAt = <String?, DateTime>{};

  @override
  Future<void> connect(String? address) async {
    final state = _state;
    if (state.answers(address) || _attempts.containsKey(address)) return;
    final attempt = _attempts[address] = Completer<void>();
    bool current() => identical(_attempts[address], attempt);
    _retries.remove(address)?.cancel();
    try {
      final refusal = _refusal(address);
      if (refusal != null) {
        state.failHost(address, refusal);
      } else {
        final host = await _open(address);
        final machine = address == null ? null : await _kindOf(host);
        if (!current()) {
          host.close();
          return;
        }
        await state.addHost(address, host, machine: machine);
        _connectedAt[address] = _clock();
      }
    } on Object catch (error) {
      if (current()) state.failHost(address, hostProblem(address, error));
    } finally {
      if (current()) _attempts.remove(address);
      attempt.complete();
    }
  }

  Future<String> _kindOf(HostBackend host) async {
    try {
      return await _machineOf(host);
    } on Object {
      return 'server';
    }
  }

  bool _retryLater(String? address) {
    final since = _connectedAt.remove(address);
    if (since != null && _clock().difference(since) >= _stableAfter) {
      _failures.remove(address);
    }
    final firstLoss = since != null && (_failures[address] ?? 0) == 0;
    if (_refusal(address) != null) return false;
    final failures = (_failures[address] ?? 0) + 1;
    _failures[address] = failures;
    final random = _random.nextDouble();
    final delay = firstLoss
        ? Duration(milliseconds: (250 * (0.5 + random / 2)).round())
        : retryDelay(failures - 1, random);
    _retries[address]?.cancel();
    _retries[address] = Timer(delay, () {
      _retries.remove(address);
      unawaited(connect(address));
    });
    return true;
  }

  void retryAll() {
    for (final address in _state.hostProblems.value.keys.toList()) {
      _failures.remove(address);
      unawaited(connect(address));
    }
  }

  void networkChanged() {
    retryAll();
    for (final address in _state.hostAddresses.whereType<String>()) {
      _state.hostOf(address, null)?.probe().ignore();
    }
  }

  String? _refusal(String? address) {
    final home = _environment['META_HARNESS_HOME'];
    if (address == null && home != null && !File(home).isAbsolute) {
      return 'META_HARNESS_HOME must be an absolute path: $home';
    }
    return null;
  }

  HostBackend _connected(String? address, [String? environment]) =>
      _state.answers(address)
      ? _state.liveHost(address, environment)
      : throw AgentHostsError(
          'Liquid is not connected to ${address ?? thisMacName}.',
        );

  @override
  Future<BridgeFollows?> follows(
    String? address, {
    String? environment,
  }) async => _connected(address, environment).capabilitiesFollows();

  @override
  Future<void> follow(
    String? address,
    BridgeFollows follows, {
    String? environment,
  }) async => _connected(address, environment).capabilitiesFollow(follows);

  @override
  Listenable get connections => _state.hostProblems;

  @override
  bool online(String? address) => _state.answers(address);

  @override
  String? environmentOf(String? address) => _state.environmentOf(address);

  @override
  Future<BridgeApplyReport> apply(
    String? address,
    BridgeFollows follows,
    BridgeCapabilities desired,
    List<BridgeBlock> overwrite,
    List<BridgeBlock> leave, {
    String? environment,
  }) async => _connected(
    address,
    environment,
  ).capabilitiesApply(follows, desired, overwrite, leave);

  @override
  Future<BridgeApplyReport> compare(
    String? address,
    String workspace,
    BridgeCapabilities desired, {
    String? environment,
  }) async =>
      _connected(address, environment).capabilitiesCompare(workspace, desired);

  @override
  Future<BridgeCapabilities> current(
    String? address, {
    String? environment,
  }) async => _connected(address, environment).capabilitiesCurrent();

  @override
  Future<BridgeGitHubStatus> githubStatus(String? address) async =>
      _connected(address).githubStatus();

  @override
  Future<BridgeVersions> versions(
    String? address, {
    String? environment,
  }) async => _connected(address, environment).capabilitiesVersions();

  @override
  Future<void> setVersionCheck(
    String? address, {
    required bool on,
    String? environment,
  }) async => _connected(address, environment).capabilitiesSetVersionCheck(on);

  @override
  Future<List<String>> fixVersion(
    String? address,
    String server, {
    String? environment,
  }) async => _connected(address, environment).capabilitiesFixVersion(server);

  @override
  Future<List<BridgeServerTools>> serverTools(
    String? address, {
    String? environment,
  }) async => _connected(address, environment).capabilitiesServerTools();

  @override
  Future<BridgeServerTools> lookUpTools(
    String? address,
    String server, {
    String? environment,
  }) async => _connected(address, environment).capabilitiesLookUpTools(server);

  @override
  Future<BridgeFollowedSets> sets(
    String? address, {
    String? environment,
  }) async => _connected(address, environment).capabilitiesSets();

  @override
  Future<Map<String, int>> setThreads(
    String? address, {
    String? environment,
  }) async => _connected(address, environment).capabilitiesSetThreads();

  @override
  Future<BridgeCheck> check(
    String? address,
    String file,
    String text, {
    required bool mcpServer,
    String? environment,
  }) async => _connected(
    address,
    environment,
  ).capabilitiesCheck(file, text, mcpServer: mcpServer);

  @override
  void disconnect(String address) {
    _attempts.remove(address);
    _retries.remove(address)?.cancel();
    _connectedAt.remove(address);
    _failures.remove(address);
    unawaited(_state.removeHost(address));
  }

  @override
  Future<String?> startOn(String? address) async {
    final state = _state;
    if (!state.answers(address)) {
      await (_attempts[address]?.future ?? connect(address));
    }
    if (!state.answers(address)) {
      return state.hostProblems.value[address] ??
          'Liquid could not connect to the agent host.';
    }
    await state.startOn(address);
    return null;
  }

  static Future<HostBackend> _connect(String? address, String? home) async {
    final host = address == null
        ? await AgentHost.connect(home: home)
        : await AgentHost.connectRemote(address: address);
    return HostBackend(host);
  }
}

Future<WorkspaceOpened> openWorkspace(String dir, {required bool show}) async {
  final LiquidWorkspace workspace;
  try {
    if (await LiquidWorkspace.missingFile(dir: dir) case final missing?) {
      return (state: null, problem: null, missing: missing);
    }
    workspace = await LiquidWorkspace.open(dir: dir);
  } on Object catch (error) {
    return (
      state: null,
      problem: 'The Workspace did not open: $error',
      missing: null,
    );
  }
  final (state, problem) = await startWorkspace(
    workspace,
    show: show,
    layout: SettingsFile(File('$dir/sidebar.json')),
  );
  return (state: state, problem: problem, missing: null);
}

Future<(WorkspaceState, String?)> startWorkspace(
  LiquidWorkspace workspace, {
  required bool show,
  SettingsFile? layout,
}) async {
  final state = WorkspaceState(workspace, layout: layout);
  try {
    state.open.value = await state.start(show: show);
  } on Object catch (error) {
    return (state, 'The Workspace did not load: $error');
  }
  final channel = await workspace.channelNotice();
  final link = await workspace.liqNotice();
  if (link != null) state.report(link);
  return (
    state,
    channel == null ? null : 'The Workspace channel is off: $channel',
  );
}
