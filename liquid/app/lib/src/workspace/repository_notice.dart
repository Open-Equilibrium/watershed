import 'package:flutter/material.dart';

import '../controls.dart';
import '../theme/tokens.g.dart';
import 'repository_rows.dart';
import 'repository_source_actions.dart';

Widget? repositoryNoticeOf(
  WsPalette ws,
  RepositoryList list, {
  required String host,
  required String nouns,
  required CheckoutHost? other,
  required VoidCallback onRetry,
  required ValueChanged<CheckoutHost> onReadThrough,
  required VoidCallback onChangeRepository,
  required VoidCallback onRemoveSource,
}) {
  Widget notice(String text, [List<Widget> actions = const []]) => Semantics(
    key: const Key('repository notice'),
    liveRegion: true,
    container: true,
    child: WarningNotice(text, actions: actions),
  );
  final retry = SecondaryButton(label: 'Retry', onPressed: onRetry);
  final elsewhere = [
    if (other != null)
      SecondaryButton(
        label: 'Read through ${other.name}',
        onPressed: () => onReadThrough(other),
      ),
    retry,
  ];
  final checkAgain = SecondaryButton(label: 'Check again', onPressed: onRetry);
  return switch (list.problem) {
    null => null,
    RepositoryProblem.signedOut => notice(
      'GitHub is not signed in on $host. Sign in from a terminal there:',
      [
        SelectableText(
          'gh auth login',
          style: TextStyle(
            color: ws.warning,
            fontSize: WsMetrics.fsCompact,
            fontFamily: 'monospace',
          ),
        ),
        checkAgain,
      ],
    ),
    RepositoryProblem.unknownAuth => notice(
      'Can’t tell if GitHub is signed in on $host.',
      [checkAgain],
    ),
    RepositoryProblem.cliMissing => notice(
      'Install the GitHub CLI (gh) on $host',
      [checkAgain],
    ),
    RepositoryProblem.rateLimited => notice(
      'GitHub’s rate limit is reached on $host. Refresh is available again in a minute.',
    ),
    RepositoryProblem.notFound => notice('Not found or no access', [
      SecondaryButton(
        label: 'Change repository…',
        onPressed: onChangeRepository,
      ),
      SecondaryButton(label: 'Remove Source…', onPressed: onRemoveSource),
    ]),
    RepositoryProblem.unreachable => notice('Can’t reach $host.', elsewhere),
    RepositoryProblem.noCheckout => notice(
      'No checkout here. No project on $host has this repository as a remote.',
      elsewhere,
    ),
    RepositoryProblem.other => notice(
      list.problemText ?? 'GitHub could not list the $nouns.',
      [retry],
    ),
  };
}
