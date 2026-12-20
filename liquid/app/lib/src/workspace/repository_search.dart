import '../rust/api/source.dart';
import 'repository_reads.dart';
import 'repository_rows.dart';

typedef RepositoryFind = ({
  String area,
  BridgeSource source,
  BridgeSourceList list,
  RepositoryRow row,
});

final _numbered = RegExp(r'^#(\d+)$');
final _trailingNumber = RegExp(r'(\d+)$');

int? _numberOf(RepositoryRow row) => switch (row) {
  PullRequestRow(:final summary) => summary.number,
  IssueRow(:final summary) => int.tryParse(
    _trailingNumber.firstMatch(summary.displayKey)?.group(1) ?? '',
  ),
  _ => null,
};

BridgeSourceList? _listOf(RepositoryRow row) => switch (row) {
  PullRequestRow() => BridgeSourceList.pullRequests,
  IssueRow() => BridgeSourceList.issues,
  _ => null,
};

int? typedNumber(String text) =>
    int.tryParse(_numbered.firstMatch(text.trim())?.group(1) ?? '');

List<RepositoryFind> findLoadedRows({
  required RepositoryCache cache,
  required Iterable<(String, BridgeSource)> sources,
  required String text,
}) {
  final needle = text.trim().toLowerCase();
  final found = <RepositoryFind>[];
  for (final (area, source) in sources) {
    final seen = <(BridgeSourceList, String)>{};
    for (final row in cache.rowsOf(source.id)) {
      final list = _listOf(row);
      if (list == null || !row.title.toLowerCase().contains(needle)) continue;
      if (seen.add((list, row.key))) {
        found.add((area: area, source: source, list: list, row: row));
      }
    }
  }
  return found;
}

Future<List<RepositoryFind>> findNumberedRows({
  required RepositoryReads reads,
  required Iterable<(String, BridgeSource, String?)> sources,
  required int number,
  required bool Function() current,
}) async {
  final found = <RepositoryFind>[];
  for (final (area, source, readThrough) in sources) {
    final repository = source.repository;
    if (repository == null) continue;
    for (final list in const [
      BridgeSourceList.pullRequests,
      BridgeSourceList.issues,
    ]) {
      if (!current()) return found;
      final rows = RepositoryList()
        ..bind(
          reads: reads,
          repository: repository,
          environment: readThrough ?? reads.threadsEnvironment,
          onNotFound: () {},
        );
      final hit = <RepositoryRow>[];
      try {
        await rows.refresh(
          RepositoryQuery(
            list: list,
            filters: const {'state': 'all'},
            search: '$number',
          ),
        );
        hit.addAll(rows.rows.where((row) => _numberOf(row) == number));
      } finally {
        rows.dispose();
      }
      for (final row in hit) {
        found.add((area: area, source: source, list: list, row: row));
      }
      if (hit.isNotEmpty) break;
    }
  }
  return found;
}
