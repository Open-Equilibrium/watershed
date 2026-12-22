import '../agent/checkout_pull_request.dart' show StartPlace;
import '../rust/api/git.dart';
import '../rust/api/github.dart';
import '../rust/api/session.dart';
import '../rust/api/source.dart';
import '../session/backend.dart';
import '../session/session_state.dart';

StartPlace placeOf(RepositoryCheckout checkout) => (
  address: checkout.address,
  environment: checkout.environment,
  root: checkout.root,
);

abstract interface class RepositoryReads {
  String? get threadsEnvironment;

  bool connected(String? environment);

  String hostName(String? environment);

  Future<RepositoryCheckout?> checkout(
    BridgeSourceRepository repository,
    String? environment,
  );

  Future<BridgeGitHubRepositoryLookup> lookup(
    BridgeSourceRepository repository,
    String? environment,
  );

  Future<BridgeGitHubStatus> githubStatus(String? environment);

  Future<List<BridgeHostThread>> threads(
    BridgeSourceRepository repository,
    String? environment,
  );
}

class SessionRepositoryReads implements RepositoryReads {
  SessionRepositoryReads(this._session);

  final SessionState _session;

  @override
  String? get threadsEnvironment =>
      _session.environmentOf(_session.viewAddress);

  ({String? address})? _host(String? environment) {
    if (environment == null) return null;
    for (final address in _session.hostAddresses) {
      if (_session.answers(address) &&
          _session.environmentOf(address) == environment) {
        return (address: address);
      }
    }
    return null;
  }

  @override
  bool connected(String? environment) => _host(environment) != null;

  @override
  String hostName(String? environment) => switch (_host(environment)) {
    final host? => _session.hostNameOf(host.address),
    null => 'the agent host',
  };

  @override
  Future<RepositoryCheckout?> checkout(
    BridgeSourceRepository repository,
    String? environment,
  ) async {
    final host = _host(environment);
    return host == null
        ? null
        : _session.repositoryPages.repository(repository, host.address);
  }

  @override
  Future<BridgeGitHubRepositoryLookup> lookup(
    BridgeSourceRepository repository,
    String? environment,
  ) async {
    final host = _host(environment);
    if (host == null) {
      return const BridgeGitHubRepositoryLookup(
        reason: BridgeReadProblem.unreachable,
      );
    }
    try {
      return await _session.lookupRepositoryOf(
        host.address,
        '${repository.owner}/${repository.name}',
      );
    } on Object catch (error) {
      return BridgeGitHubRepositoryLookup(
        reason: BridgeReadProblem.other,
        detail: '$error',
      );
    }
  }

  @override
  Future<BridgeGitHubStatus> githubStatus(String? environment) async {
    final host = _host(environment);
    return host == null
        ? const BridgeGitHubStatus(state: BridgeGitHubState.unknown)
        : _session.githubStatusOf(host.address);
  }

  @override
  Future<List<BridgeHostThread>> threads(
    BridgeSourceRepository repository,
    String? environment,
  ) async {
    final host = _host(environment);
    if (host == null) return const [];
    final roots = await _session.repositoryPages.rootsOf(
      repository,
      host.address,
    );
    if (roots.isEmpty) return const [];
    return [
      for (final listed in await _session.hostThreadsOf(host.address))
        if (roots.contains(listed.root)) listed,
    ];
  }
}
