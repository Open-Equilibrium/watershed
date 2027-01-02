import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../controls.dart';
import '../menu.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import 'session_card_rows.dart';

class const EnvironmentRow({
  super.key,
  required final SessionState state,
  required final String host,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => ValueListenableBuilder(
    valueListenable: state.recent,
    builder: (context, _, _) {
      final ws = context.ws;
      final listed = state.thread.listed;
      final worktree = listed?.thread.worktree;
      final path = worktree ?? listed?.root;
      final row = CardRow(
        key: const Key('workspace-row'),
        children: [
          Icon(LucideIcons.server, size: 16, color: ws.textFaint),
          Flexible(child: OneLine(host, null)),
          Tooltip(
            triggerMode: path == null ? null : TooltipTriggerMode.manual,
            message: path ?? 'Local checkout',
            child: Icon(
              worktree == null ? LucideIcons.folder : LucideIcons.folderGit,
              size: 16,
              color: ws.textFaint,
            ),
          ),
        ],
      );
      if (path == null) return row;
      return MenuGesture(
        key: ValueKey(path),
        excludeFromSemantics: true,
        onSecondaryTapUp: (details) =>
            _copyMenu(context, details.globalPosition, path),
        child: row,
      );
    },
  );

  Future<void> _copyMenu(BuildContext context, Offset at, String path) async {
    final copy = await showContextMenu<bool>(
      context,
      at,
      (choose) => [MenuRow(label: 'Copy full path', onTap: () => choose(true))],
    );
    if (copy != true) return;
    await Clipboard.setData(ClipboardData(text: path));
    state.notify(.info, 'Path copied: $path');
  }
}
