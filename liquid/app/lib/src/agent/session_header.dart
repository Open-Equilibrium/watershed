import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../controls.dart';
import '../menu.dart';
import '../session/projects.dart';
import '../session/session_state.dart';
import '../shortcuts/keymap.dart';
import '../shortcuts/shortcut_reveal.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'session_card_area.dart';
import 'session_card_layout.dart';
import 'sidebar.dart';

class SessionHeader extends StatelessWidget {
  const SessionHeader({
    super.key,
    required this.state,
    required this.card,
    required this.toggleFocus,
    required this.onDetails,
  });

  final SessionState state;
  final CardVisibility card;
  final FocusNode toggleFocus;
  final VoidCallback onDetails;

  String get _project {
    final root = _folder(state);
    return root == null || state.isNoProjectRoot(root)
        ? 'No project'
        : projectName(root);
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    Widget chip(String text) => Container(
      margin: const EdgeInsets.only(left: WsMetrics.space3),
      padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space2),
      decoration: BoxDecoration(
        borderRadius: BorderRadius.circular(WsMetrics.radius),
        border: Border.all(color: ws.borderStrong),
      ),
      child: Text(
        text,
        maxLines: 1,
        overflow: TextOverflow.ellipsis,
        style: TextStyle(color: ws.textMuted, fontSize: WsMetrics.fsSmall),
      ),
    );
    return Container(
      key: const Key('session-header'),
      height: WsMetrics.rowHeader,
      padding: const EdgeInsets.only(
        left: WsMetrics.space7,
        right: WsMetrics.space5,
      ),
      child: Row(
        children: [
          Expanded(
            child: Row(
              children: [
                Flexible(
                  child: ListenableBuilder(
                    listenable: Listenable.merge([
                      state.startRoot,
                      state.thread.sessionTitle,
                    ]),
                    builder: (context, _) => Text(
                      _project,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: TextStyle(
                        color: ws.textMuted,
                        fontSize: WsMetrics.fsSmall,
                      ),
                    ),
                  ),
                ),
                Icon(
                  LucideIcons.chevronRight,
                  size: WsMetrics.iconSm,
                  color: ws.textFaint,
                ),
                Flexible(
                  child: SessionTitle(
                    key: ObjectKey(state.thread),
                    state: state,
                    style: Theme.of(context).textTheme.labelMedium
                        ?.copyWith(fontWeight: WsMetrics.fwSemibold),
                  ),
                ),
                _ThreadMenu(state: state),
                Flexible(
                  child: ListenableBuilder(
                    listenable: state.thread.sessionBuiltIn,
                    builder: (context, _) => state.thread.sessionBuiltIn.value
                        ? chip('Tide')
                        : const SizedBox.shrink(),
                  ),
                ),
              ],
            ),
          ),
          _DetailsButton(card: card, focus: toggleFocus, onPressed: onDetails),
        ],
      ),
    );
  }
}

String? _folder(SessionState state) =>
    state.thread.session == null ? state.startRoot.value : state.thread.root;

class _ThreadMenu extends StatelessWidget {
  const _ThreadMenu({required this.state});

  final SessionState state;

  @override
  Widget build(BuildContext context) => ValueListenableBuilder<GitState>(
    valueListenable: state.thread.git,
    builder: (context, git, _) => ListenableBuilder(
      listenable: Listenable.merge([
        git.status,
        git.problem,
        state.thread.status,
      ]),
      builder: (context, _) {
        final root = _folder(state);
        final status = git.status.value;
        final initialize =
            root != null &&
            !state.isNoProjectRoot(root) &&
            git.problem.value == null &&
            status != null &&
            !status.repository;
        final running = state.thread.status.value != RunStatus.idle;
        return MenuButton<VoidCallback>(
          icon: LucideIcons.chevronDown,
          tooltip: 'Thread menu',
          entries: (choose) => [
            MenuRow(
              label: 'Rename thread',
              onTap: () => choose(() => state.thread.renaming.value = true),
            ),
            MenuRow(
              label: 'Copy thread ID',
              onTap: () => choose(
                () => unawaited(
                  Clipboard.setData(
                    ClipboardData(text: state.thread.session?.id ?? ''),
                  ),
                ),
              ),
            ),
            if (initialize)
              MenuRow(
                label: 'Initialize Git',
                icon: LucideIcons.gitBranchPlus,
                onTap: running
                    ? null
                    : () => choose(() => unawaited(git.initialize())),
                disabledReason: running
                    ? 'Stop the current turn to initialize Git.'
                    : null,
              ),
          ],
          onSelected: (action) => action(),
        );
      },
    ),
  );
}

class _DetailsButton extends StatelessWidget {
  const _DetailsButton({
    required this.card,
    required this.focus,
    required this.onPressed,
  });

  final CardVisibility card;
  final FocusNode focus;
  final VoidCallback onPressed;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: card,
    builder: (context, _) => TapRegion(
      groupId: cardTapGroup,
      child: CommandHint(
        command: Command.sessionDetails,
        child: LiquidIconButton(
          key: const Key('session-card-toggle'),
          icon: LucideIcons.slidersHorizontal,
          tooltip: 'Toggle thread details',
          on: card.shown,
          focusNode: focus,
          onPressed: onPressed,
        ),
      ),
    ),
  );
}

class CommandHint extends StatelessWidget {
  const CommandHint({super.key, required this.command, required this.child});

  final Command command;
  final Widget child;

  @override
  Widget build(BuildContext context) {
    final keys = Keymap.of(context);
    final label = keys.label(command);
    if (!ShortcutReveal.shown(context) ||
        label.isEmpty ||
        label == keys.menu(command)?.label) {
      return child;
    }
    return Stack(
      clipBehavior: Clip.none,
      children: [
        child,
        Positioned(top: -11, right: -14, child: KeyBadge(label)),
      ],
    );
  }
}
