import 'package:flutter/material.dart';
import 'package:flutter/semantics.dart';

import '../controls.dart';
import '../theme/theme.dart';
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
    .signedOut => notice(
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
    .unknownAuth => notice('Can’t tell if GitHub is signed in on $host.', [
      checkAgain,
    ]),
    .cliMissing => notice('Install the GitHub CLI (gh) on $host', [checkAgain]),
    .rateLimited => notice(
      'GitHub’s rate limit is reached on $host. Refresh is available again in a minute.',
    ),
    .notFound => notice('Not found or no access', [
      SecondaryButton(
        label: 'Change repository…',
        onPressed: onChangeRepository,
      ),
      SecondaryButton(label: 'Remove Source…', onPressed: onRemoveSource),
    ]),
    .unreachable => notice('Can’t reach $host.', elsewhere),
    .noCheckout => notice(
      'No checkout here. No project on $host has this repository as a remote.',
      elsewhere,
    ),
    .other => notice(list.problemText ?? 'GitHub could not list the $nouns.', [
      retry,
    ]),
  };
}

class const NewRowsNotice({
  super.key,
  required final String text,
  required final VoidCallback onShow,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Center(
      child: Semantics(
        sortKey: const OrdinalSortKey(0),
        liveRegion: true,
        button: true,
        label: text,
        excludeSemantics: true,
        onTap: onShow,
        child: InkWell(
          key: const Key('new rows'),
          onTap: onShow,
          borderRadius: .circular(WsMetrics.radius),
          child: Container(
            padding: const .symmetric(
              horizontal: WsMetrics.space3,
              vertical: WsMetrics.space1,
            ),
            decoration: roundedBox(ws.accent),
            child: Text(text, style: compactStyle(ws.onAccent)),
          ),
        ),
      ),
    );
  }
}
