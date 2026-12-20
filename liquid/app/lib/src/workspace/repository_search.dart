import '../rust/api/source.dart';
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

Future<List<RepositoryFind>> findRepositoryRows({
  required RepositoryReads reads,
  required Iterable<(String, BridgeSource, String?)> sources,
  required String text,
}) async {
  final typed = text.trim();
  final number = int.tryParse(_numbered.firstMatch(typed)?.group(1) ?? '');
  final found = <RepositoryFind>[];
  for (final (area, source, readThrough) in sources) {
    final repository = source.repository;
    if (repository == null) continue;
    for (final list in const [
      BridgeSourceList.pullRequests,
      BridgeSourceList.issues,
    ]) {
      final rows = RepositoryList()
        ..bind(
          reads: reads,
          repository: repository,
          environment: readThrough ?? reads.threadsEnvironment,
          onNotFound: () {},
        );
      try {
        await rows.refresh(
          RepositoryQuery(list: list, search: number?.toString() ?? typed),
        );
        for (final row in rows.rows) {
          final hit = number != null
              ? _numberOf(row) == number
              : row.title.toLowerCase().contains(typed.toLowerCase());
          if (hit) {
            found.add((area: area, source: source, list: list, row: row));
          }
        }
      } finally {
        rows.dispose();
      }
    }
  }
  return found;
}
