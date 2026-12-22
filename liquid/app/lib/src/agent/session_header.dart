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
import 'git_actions.dart';
import 'right_panels.dart';
import 'session_card_area.dart';
import 'session_card_layout.dart';
import 'session_title.dart';

class SessionHeader extends StatelessWidget {
  const SessionHeader({
    super.key,
    required this.state,
    required this.card,
    required this.toggleFocus,
    required this.onDetails,
    required this.panels,
    required this.onPanel,
  });

  final SessionState state;
  final CardVisibility card;
  final FocusNode toggleFocus;
  final VoidCallback onDetails;
  final RightPanels panels;
  final VoidCallback onPanel;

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
      decoration: roundedBox(null, border: ws.borderStrong),
      child: Text(
        text,
        maxLines: 1,
        overflow: TextOverflow.ellipsis,
        style: smallStyle(ws.textMuted),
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
                      style: smallStyle(ws.textMuted),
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
          ListenableBuilder(
            listenable: panels,
            builder: (context, _) => CommandHint(
              command: Command.rightPanel,
              child: LiquidIconButton(
                key: const Key('right panel toggle'),
                icon: LucideIcons.panelRight,
                tooltip: 'Toggle right panel',
                on: panels.tabs.shown,
                onPressed: onPanel,
              ),
            ),
          ),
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
  Widget build(BuildContext context) => GitStatusBuilder(
    state: state,
    builder: (git) => ListenableBuilder(
      listenable: Listenable.merge([git.running, state.thread.status]),
      builder: (context, _) {
        final thread = state.thread;
        final initialize = gitInitOffer(state, git);
        return MenuButton<VoidCallback>(
          icon: LucideIcons.chevronDown,
          tooltip: 'Thread menu',
          entries: (choose) => [
            MenuRow(
              label: 'Rename thread',
              onTap: () => choose(() => thread.renaming.value = true),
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
            if (initialize.offered)
              MenuRow(
                label: 'Initialize Git',
                icon: LucideIcons.gitBranchPlus,
                onTap: initialize.blocked == null
                    ? () => choose(() => unawaited(git.initialize()))
                    : null,
                disabledReason: initialize.blocked,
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
