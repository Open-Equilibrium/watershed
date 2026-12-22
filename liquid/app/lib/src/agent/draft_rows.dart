import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../controls.dart';
import '../format.dart';
import '../session/pasted_keys.dart';
import '../session/projects.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/open_aside.dart';
import 'session_menus.dart';
import 'side_row.dart';

class DraftRows extends StatelessWidget {
  const DraftRows({
    super.key,
    required this.state,
    required this.shown,
    required this.onShow,
    required this.onProjectSettings,
  });

  final SessionState state;
  final bool shown;
  final VoidCallback onShow;
  final void Function(ProjectPlace project)? onProjectSettings;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: Listenable.merge([
      state.composerDrafts,
      state.sidebar,
      state.open,
    ]),
    builder: (context, _) {
      final drafts = state.unsentDrafts;
      if (drafts.isEmpty) return const SizedBox.shrink();
      return Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          for (final unsent in drafts)
            _DraftRow(
              key: ValueKey(unsent.draft.key.thread),
              state: state,
              unsent: unsent,
              selected: shown && identical(unsent.draft, state.thread),
              onShow: onShow,
              onProjectSettings: onProjectSettings,
            ),
          Divider(
            height: WsMetrics.space4,
            thickness: 1,
            indent: sideInset,
            endIndent: sideInset,
            color: context.ws.border,
          ),
        ],
      );
    },
  );
}

class _DraftRow extends StatelessWidget {
  const _DraftRow({
    super.key,
    required this.state,
    required this.unsent,
    required this.selected,
    required this.onShow,
    required this.onProjectSettings,
  });

  final SessionState state;
  final UnsentDraft unsent;
  final bool selected;
  final VoidCallback onShow;
  final void Function(ProjectPlace project)? onProjectSettings;

  void _copy(String text) =>
      unawaited(Clipboard.setData(ClipboardData(text: text)));

  void _discard() => state.discardDraft(unsent.draft);

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final draft = unsent.draft;
    final root = draft.startRoot.value;
    final path = draft.worktree.value ?? root;
    final branch = draft.base.value;
    final (:text, :attachments, :keys) = unsent.preview;
    final firstLine = withSecuredKeyNames(text.trim()).split('\n').first;
    final preview = firstLine.isNotEmpty
        ? firstLine
        : keys > 0
        ? 'API key'
        : plural(attachments, 'attachment');
    void open() {
      state.openDraft(draft);
      onShow();
    }

    return RowMenu(
      actions: [
        openInNewTab(context, open),
        null,
        if (path != null)
          RowAction.submenu('Copy', [
            RowAction('Path', () => _copy(path)),
            if (branch != null) RowAction('Branch', () => _copy(branch)),
          ]),
        if ((root, onProjectSettings) case (
          final root?,
          final onProjectSettings?,
        ))
          RowAction(
            'Project settings',
            () => onProjectSettings((address: draft.startAddress, root: root)),
          ),
        if (path != null) null,
        RowAction('Discard draft', _discard, danger: true),
      ],
      tools: [
        LiquidIconButton(
          icon: LucideIcons.x,
          tooltip: 'Discard draft',
          onPressed: _discard,
        ),
      ],
      builder: (context, menu, _) => Semantics(
        selected: selected,
        label: 'Unsent draft',
        child: SideTap(
          key: Key('draft-${draft.key.thread}'),
          onTap: open,
          child: Ink(
            decoration: ShapeDecoration(
              color: selected ? ws.hover : null,
              shape: sideRowShape,
            ),
            padding: const EdgeInsets.symmetric(
              horizontal: sideInset,
              vertical: WsMetrics.space2,
            ),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Row(
                  spacing: WsMetrics.space2,
                  children: [
                    Icon(
                      LucideIcons.pencilLine,
                      size: WsMetrics.iconSm,
                      color: ws.textMuted,
                    ),
                    Expanded(
                      child: Text(
                        root == null ? 'No project' : projectName(root),
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: smallStyle(ws.textFaint),
                      ),
                    ),
                    menu,
                  ],
                ),
                Text(preview, maxLines: 1, overflow: TextOverflow.ellipsis),
              ],
            ),
          ),
        ),
      ),
    );
  }
}
