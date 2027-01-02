import 'package:flutter/widgets.dart';

import '../finishing.dart';
import '../rust/third_party/liquid_core.dart';
import '../rust/api/github.dart';
import '../rust/api/session.dart';
import '../rust/api/source.dart';
import '../session/backend.dart';
import '../session/session_state.dart';
import 'repository_reads.dart';
import 'repository_rows.dart';
import 'repository_source_actions.dart' show CheckoutHost;

typedef OpenCheckout = Future<RepositoryCheckout?> Function();

@immutable
abstract class const ListScope() {
  Object get id;
  String get label;
  String get host;
  String? get environment;
  bool get connected;
  String? get forge => 'GitHub';
  bool get several => false;
  bool get mixed => false;

  Future<RepositoryCheckout?> checkout();
  Future<BridgeGitHubStatus> githubStatus();
  Future<List<BridgeHostThread>> threads();

  List<String> projectsOf(RepositoryCheckout checkout) => [checkout.root];
  String? projectOf(RepositoryCheckout checkout) => checkout.root;

  String? unopenable(RepositoryRow row) => row.target.environment == environment
      ? null
      : 'This was listed from another agent host. Refresh the list and open it again.';

  OpenCheckout opening(RepositoryRow row, RepositoryCheckout? known) {
    final root = row is IssueRow ? known?.root : row.target.project;
    final once = known == null || known.root != root
        ? checkout()
        : Future.value(known);
    return () async {
      final found = await once;
      return root == null || found?.root == root ? found : null;
    };
  }

  @override
  bool operator ==(Object other) => other is ListScope && other.id == id;

  @override
  int get hashCode => id.hashCode;
}

class const RepositoryScope(
  final RepositoryReads reads,
  final SourceRepository repository,
  @override final String? environment,
) extends ListScope {
  @override
  Object get id => (repository, environment);

  @override
  String get label => '${repository.owner}/${repository.name} on GitHub';

  @override
  String get host => reads.hostName(environment);

  @override
  bool get connected => reads.connected(environment);

  @override
  Future<RepositoryCheckout?> checkout() =>
      reads.checkout(repository, environment);

  @override
  Future<BridgeGitHubStatus> githubStatus() => reads.githubStatus(environment);

  @override
  Future<List<BridgeHostThread>> threads() =>
      reads.threads(repository, environment);
}

typedef ViewCopies = ({String from, List<BridgeSourceTab> views});

abstract class ListPlace() extends ChangeNotifier {
  BridgeSourceList get kind;
  SessionState get session;
  String get name;
  Finishing get finishing => session.finishing;
  RepositoryCache get lists;
  bool get onDevice => false;
  Future<List<ViewCopies>> copies();

  Future<ListScope?> scope();
  Widget? missing(VoidCallback retry) => null;
  String listKey(BridgeSourceTab view);
  void lost();
  Future<List<CheckoutHost>> hosts(ListScope scope);
  Future<void> readThrough(CheckoutHost host);
  List<Widget> goneActions(VoidCallback retry);
  VoidCallback? get onSettings => null;
  void report(String problem);

  Future<List<BridgeSourceTab>> views();
  String? get chosen => null;
  String searchOf(String? view) => '';
  void choose(BridgeSourceTab view) {}
  bool drifted(BridgeSourceTab view) => false;
  Future<void> keep(BridgeSourceTab view) async {}

  Future<String> add(
    String name,
    SourceTabSetup setup, {
    required String? after,
  });
  Future<void> save(BridgeSourceTab view);
  Future<void> rename(BridgeSourceTab view, String name);
  Future<void> remove(BridgeSourceTab view);
  Future<void> move(String view, String? after);
  String? linkOf(BridgeSourceTab view);
}
