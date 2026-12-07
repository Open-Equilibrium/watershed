import 'package:flutter/material.dart';

import '../rust/api/details.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'session_card_rows.dart';

/// T3's Repositories: the repositories the thread changed, four at first, each with its branch,
/// pull request number and changes. Their Git actions are not shown here yet.
class RepositoriesSection extends StatelessWidget {
  const RepositoriesSection({
    super.key,
    required this.repositories,
    required this.divided,
  });

  final List<BridgeRepository> repositories;
  final bool divided;

  @override
  Widget build(BuildContext context) => CardSection(
    divided: divided,
    children: [
      const CardHeading(title: 'Repositories'),
      PagedRows(
        initial: 4,
        collapsible: true,
        rows: [
          for (final repository in repositories)
            _RepositoryRow(repository: repository),
        ],
      ),
    ],
  );
}

class _RepositoryRow extends StatelessWidget {
  const _RepositoryRow({required this.repository});

  final BridgeRepository repository;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final muted = TextStyle(
      fontSize: WsMetrics.fsSmall,
      fontWeight: WsMetrics.fwRegular,
      color: ws.textMuted,
    );
    final numbers = monoStyle(context)
        .copyWith(fontSize: WsMetrics.fsSmall, fontWeight: WsMetrics.fwRegular);
    final pull = repository.pullRequest;
    final changed = repository.changedFiles > 0;
    final branch = !repository.isRepository
        ? 'Not a Git repository'
        : repository.branch ?? 'Detached HEAD';
    return CardRow(
      children: [
        Icon(LucideIcons.folderGit, size: 16, color: ws.textFaint),
        Flexible(
          child: Text(
            repository.name,
            maxLines: 1,
            overflow: TextOverflow.ellipsis,
          ),
        ),
        Flexible(
          child: Text(
            branch,
            maxLines: 1,
            overflow: TextOverflow.ellipsis,
            style: muted,
          ),
        ),
        if (pull != null) Text('#$pull', style: muted),
        if (changed) ...[
          Text(
            '+${repository.insertions}',
            style: numbers.copyWith(color: ws.success),
          ),
          Text(
            '−${repository.deletions}',
            style: numbers.copyWith(color: ws.danger),
          ),
        ],
      ],
    );
  }
}
