import 'package:flutter/material.dart';

import '../pasted_keys/name_text.dart';

import '../controls.dart';
import '../dialog_form.dart';
import '../owned_subtree.dart';
import '../rust/api/git.dart';
import '../session/backend.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'failures.dart';

Future<void> showPublishDialog(
  BuildContext context,
  SessionState state,
  GitBackend git,
  BridgeGitStatus shown,
) async {
  final repository = TextEditingController();
  var public = false;
  String named() => repository.text.trim();
  final published = await askForm<({String name, bool pushed})>(
    context,
    FormDialog(
      title: 'Publish repository',
      action: 'Publish',
      doing: 'Publishing…',
      wait: 'Wait until the repository is published',
      fields: [repository],
      missing: () =>
          _named(named()) ? null : 'Name the repository as owner/repo',
      send: () async {
        final now = await checkCheckout(
          git,
          shown,
          checkFiles: false,
          checkRemote: true,
        );
        if (!context.mounted) throw StateError('The project closed.');
        await git.publish('github', named(), public: public);
        return (name: named(), pushed: now.headSha != null);
      },
      failed: (error) => 'Publish failed. $error',
      unseen: (error) => state.failed('Publish failed', error),
      children: (context, form) => [
        Text(
          'Pick where to host it, then point us at a repo to push to.',
          style: DangerDialog.text(context),
        ),
        const DialogLabel('Repository'),
        NameText(
          controller: repository,
          autofocus: true,
          enabled: !form.waiting,
          style: monoStyle(context),
          onSubmitted: (_) => form.submit(),
          decoration: InputDecoration(
            isDense: true,
            prefixText: 'github.com/',
            prefixStyle: monoStyle(context, color: context.ws.textMuted),
            hintText: 'owner/repo',
          ),
        ),
        const DialogLabel('Visibility'),
        Segments<bool>(
          options: const [(false, 'Private'), (true, 'Public')],
          selected: public,
          onSelect: (value) {
            if (form.waiting) return;
            public = value;
            form.changed();
          },
        ),
        Text(
          public ? 'Anyone on the web' : 'Only invited people',
          style: DangerDialog.text(context),
        ),
        if (form.waiting)
          const WarningNotice('Publishing repository to GitHub…', info: true),
      ],
    ),
  );
  if (published == null || !context.mounted) return;
  await showOwnedDialog<void>(
    context: context,
    builder: (context) => ActionDialog(
      title: 'Publish repository',
      dismiss: 'Done',
      actions: const [],
      children: [
        Row(
          spacing: WsMetrics.space3,
          children: [
            Icon(LucideIcons.check, size: 16, color: context.ws.success),
            DialogLabel(
              published.pushed ? 'Repository published' : 'Repository created',
            ),
          ],
        ),
        Text(published.name, style: monoStyle(context)),
        if (!published.pushed)
          Text(
            'Nothing was pushed, as there is no commit yet.',
            style: DangerDialog.text(context),
          ),
      ],
    ),
  );
}

bool _named(String repository) {
  final parts = repository.split('/');
  return parts.length >= 2 &&
      parts.first.trim().isNotEmpty &&
      parts.skip(1).join('/').trim().isNotEmpty;
}
