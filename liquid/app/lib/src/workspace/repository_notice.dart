import 'package:flutter/material.dart';
import 'package:flutter/semantics.dart';

import '../controls.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../told.dart';
import 'list_place.dart';
import 'repository_rows.dart';
import 'repository_source_actions.dart';

Widget? repositoryNoticeOf(
  WsPalette ws,
  RepositoryList list, {
  required ListScope scope,
  required String nouns,
  required CheckoutHost? other,
  required VoidCallback onRetry,
  required ValueChanged<CheckoutHost> onReadThrough,
  required List<Widget> gone,
  required VoidCallback? onSettings,
}) {
  final host = scope.host;
  final forge = scope.forge ?? 'The forge';
  Widget notice(String text, [List<Widget> actions = const []]) => Told(
    text,
    key: const Key('repository notice'),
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
  final kept = list.rows.isEmpty ? '' : ' Showing the last $nouns loaded.';
  return switch (list.problem) {
    null when list.notes.isEmpty => null,
    null => notice(list.notes.join('\n'), [retry]),
    .signedOut || .cliMissing when forge != 'GitHub' => notice(
      ['$forge is not set up on $host.', ?list.problemText].join(' '),
      [
        if (onSettings != null)
          SecondaryButton(label: 'Open Settings', onPressed: onSettings),
        checkAgain,
      ],
    ),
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
      '$forge’s rate limit is reached on $host. Refresh is available again in a minute.',
    ),
    .notFound => notice('Not found or no access', gone),
    .unreachable => notice('Can’t reach $host.$kept', elsewhere),
    .noCheckout => notice(
      'No checkout here. No project on $host has this repository as a remote.',
      elsewhere,
    ),
    .other => notice(list.problemText ?? '$forge could not list the $nouns.', [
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
      child: Told(
        text,
        live: false,
        child: Semantics(
          container: true,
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
      ),
    );
  }
}
