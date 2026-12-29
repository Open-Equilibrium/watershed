import 'package:flutter/widgets.dart';

import '../rust/api/github.dart';
import '../rust/api/session.dart';
import '../rust/api/source.dart';
import '../session/backend.dart';
import '../session/session_state.dart';
import 'repository_reads.dart';
import 'repository_rows.dart';
import 'repository_source_actions.dart' show CheckoutHost;

@immutable
abstract class const ListScope() {
  Object get id;
  String get label;
  String get host;
  String? get environment;
  bool get connected;

  Future<RepositoryCheckout?> checkout();
  Future<BridgeGitHubStatus> githubStatus();
  Future<List<BridgeHostThread>> threads();

  @override
  bool operator ==(Object other) => other is ListScope && other.id == id;

  @override
  int get hashCode => id.hashCode;
}

class const RepositoryScope(
  final RepositoryReads reads,
  final BridgeSourceRepository repository,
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
  RepositoryCache get lists;
  List<ViewCopies> copiesFor(List<BridgeSourceTab> views);

  Future<ListScope?> scope();
  String listKey(BridgeSourceTab view);
  void lost();
  Future<List<CheckoutHost>> hosts(ListScope scope);
  Future<void> readThrough(CheckoutHost host);
  List<Widget> goneActions(VoidCallback retry);
  void report(String problem);

  Future<List<BridgeSourceTab>> views();
  Future<String> add(
    String name,
    BridgeSourceTabSetup setup, {
    required String? after,
  });
  Future<void> save(
    BridgeSourceTab view, {
    String? name,
    BridgeSourceTabSetup? setup,
  });
  Future<void> remove(BridgeSourceTab view);
  Future<void> move(String view, String? after);
  String linkOf(BridgeSourceTab view);
}
