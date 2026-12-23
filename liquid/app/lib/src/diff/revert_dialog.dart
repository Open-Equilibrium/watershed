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
  final restoreFiles = await showOwnedDialog<bool>(
    context: context,
    builder: (context) => ActionDialog(
      title: 'Edit from here?',
      actions: [
        if (kept != .no)
          PrimaryButton(
            label: 'Revert and keep changes',
            onPressed: () => Navigator.of(context).pop(false),
          ),
        if (kept == .files)
          SecondaryButton(
            label: 'Revert files too',
            color: context.ws.danger,
            onPressed: () => Navigator.of(context).pop(true),
          ),
      ],
      children: [Text(text, style: DangerDialog.text(context))],
    ),
  );
  if (restoreFiles != null && context.mounted) {
    await thread.revert(turn, restoreFiles: restoreFiles);
  }
}
