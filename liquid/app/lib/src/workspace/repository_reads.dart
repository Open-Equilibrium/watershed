import '../rust/api/git.dart';
import '../rust/api/github.dart';
import '../rust/api/session.dart';
import '../rust/api/source.dart';
import '../session/backend.dart';
import '../session/session_state.dart';
import 'repository_rows.dart';

/// Reads repository lists through the agent hosts of a session.
class SessionRepositoryReads implements RepositoryReads {
  SessionRepositoryReads(this._session) : _pages = _session.gitPages();

  final SessionState _session;
  final GitPages _pages;

  @override
  String? get threadsEnvironment =>
      _session.environmentOf(_session.viewAddress);

  /// The connected host whose environment is [environment]; a null address
  /// is This Mac.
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
  String? addressOf(String? environment) => _host(environment)?.address;

  @override
  Future<RepositoryCheckout?> checkout(
    BridgeSourceRepository repository,
    String? environment,
  ) async {
    final host = _host(environment);
    return host == null ? null : _pages.repository(repository, host.address);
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
        : _pages.githubStatus(host.address);
  }

  @override
  Future<List<BridgeHostThread>> threads(String? environment) async {
    final host = _host(environment);
    return host == null ? const [] : _pages.threads(host.address);
  }
}
