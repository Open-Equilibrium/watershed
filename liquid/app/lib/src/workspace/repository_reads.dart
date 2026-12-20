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
  String hostName(String? address) => _session.hostNameOf(address);

  @override
  Future<RepositoryCheckout?> checkout(
    BridgeSourceRepository repository,
    String? address,
  ) => _pages.repository(repository, address);

  @override
  Future<BridgeGitHubStatus> githubStatus(String? address) =>
      _pages.githubStatus(address);

  @override
  Future<List<BridgeHostThread>> threads(String? address) =>
      _pages.threads(address);
}
