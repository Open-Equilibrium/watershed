import 'package:flutter/material.dart';

import '../controls.dart';
import '../hidden_characters.dart';
import '../rust/third_party/meta_harness_core.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'session_card_rows.dart';

class const RepositoriesSection({
  super.key,
  required final List<Repository> repositories,
  required final bool divided,
}) extends StatelessWidget {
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

class const _RepositoryRow({required final Repository repository})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final muted = smallStyle(ws.textMuted, WsMetrics.fwRegular);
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
        Flexible(child: OneLine(escapeHidden(repository.name), null)),
        Flexible(child: OneLine(escapeHidden(branch), muted)),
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
