import 'package:flutter/material.dart';

import '../controls.dart';
import '../owned_subtree.dart';
import '../session/session_state.dart';
import '../theme/theme.dart';

Future<void> confirmRevert(
  BuildContext context,
  ThreadSession thread,
  int turn,
) async {
  if (thread.status.value != RunStatus.idle) return;
  final shown = thread.turns.value
      .where((shown) => shown.number == turn)
      .firstOrNull;
  final kept =
      shown?.revertible ?? (shown != null && shown.checkpoint ? .files : null);
  const rewinds =
      'Rewind chat to before this message. Your prompt and attachments return to '
      'the composer.';
  final text = switch (kept) {
    .files => '$rewinds “Revert files too” also undoes your own edits.',
    .chat =>
      '$rewinds Files stay as they are: their state from before this message '
          'cannot be restored.',
    .sharedFolder =>
      '$rewinds Files stay as they are: they are only restored in a worktree '
          'of the thread’s own.',
    null => '$rewinds Files stay as they are.',
    .no =>
      'This chat cannot go back to before this message, because its state from '
          'then was not kept.',
  };
  final git = thread.git.value;
  final status = git.status.value;
  final turns = thread.turns.value;
  bool checking = false;
  String? failure;
  final restoreFiles = await showOwnedDialog<bool>(
    context: context,
    builder: (context) => StatefulBuilder(
      builder: (context, update) {
        Future<void> confirm(bool files) async {
          if (checking) return;
          update(() => checking = true);
          try {
            if (files) await checkCheckout(git.backend, status);
            if (!context.mounted) return;
            if (git != thread.git.value ||
                thread.status.value != RunStatus.idle ||
                turns != thread.turns.value) {
              throw StateError('The thread changed. Review the turn again.');
            }
            Navigator.of(context).pop(files);
          } on Object catch (error) {
            if (!context.mounted) return;
            update(() {
              failure = '$error';
              checking = false;
            });
          }
        }

        return ActionDialog(
          dismissible: !checking,
          dismissReason: 'Checking the checkout…',
          title: 'Edit from here?',
          actions: [
            if (kept != .no)
              PrimaryButton(
                label: 'Revert and keep changes',
                disabledReason: 'Checking the checkout…',
                onPressed: checking ? null : () => confirm(false),
              ),
            if (kept == .files)
              SecondaryButton(
                label: 'Revert files too',
                color: context.ws.danger,
                disabledReason: 'Checking the checkout…',
                onPressed: checking ? null : () => confirm(true),
              ),
          ],
          children: [
            Text(text, style: DangerDialog.text(context)),
            if (failure case final error?) WarningNotice(error, danger: true),
          ],
        );
      },
    ),
  );
  if (restoreFiles != null && context.mounted) {
    await thread.revert(turn, restoreFiles: restoreFiles);
  }
}
