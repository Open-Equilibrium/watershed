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
import 'session_menus.dart';
import 'session_title.dart';
import 'side_row.dart';
import 'thread_menu.dart';

class SessionHeader extends StatelessWidget {
  const SessionHeader({
    super.key,
    required this.state,
    required this.card,
    required this.toggleFocus,
    required this.onDetails,
    required this.panels,
    required this.onPanel,
    required this.onFind,
    required this.onNewThread,
    required this.onMove,
    required this.onProjectSettings,
  });

  final SessionState state;
  final CardVisibility card;
  final FocusNode toggleFocus;
  final VoidCallback onDetails;
  final RightPanels panels;
  final VoidCallback onPanel;
  final VoidCallback onFind;
  final VoidCallback onNewThread;
  final void Function(HostThread listed) onMove;
  final void Function(ProjectPlace project) onProjectSettings;

  String get _project {
    final root = _folder(state);
    return root == null || state.isNoProjectRoot(root)
        ? 'No project'
        : projectName(root);
  }

  VoidCallback? get _newThreadHere {
    final thread = state.thread;
    final root = thread.root;
    if (thread.session == null || root == null || state.isNoProjectRoot(root)) {
      return null;
    }
    return () {
      onNewThread();
      state.newSession(start: (address: thread.address, root: root));
    };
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
                    builder: (context, _) => _ProjectName(
                      name: _project,
                      onNewThread: _newThreadHere,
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
                _ThreadMenu(header: this),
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
                mark: panels.asksHidden ? LucideIcons.bell : null,
                tooltip: panels.asksHidden
                    ? 'Toggle right panel, $pageAsks'
                    : 'Toggle right panel',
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

class _ProjectName extends StatelessWidget {
  const _ProjectName({required this.name, required this.onNewThread});

  final String name;
  final VoidCallback? onNewThread;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    Widget text(Color color) => Text(
      name,
      maxLines: 1,
      overflow: TextOverflow.ellipsis,
      style: smallStyle(color),
    );
    final onNewThread = this.onNewThread;
    if (onNewThread == null) return text(ws.textMuted);
    return ChromeButton(
      label: 'New thread in $name',
      tooltip: 'New thread in $name',
      onPressed: onNewThread,
      builder: (context, hovered, focused) => FocusRing(
        shown: focused,
        shape: sideRowShape,
        child: text(hovered || focused ? ws.text : ws.textMuted),
      ),
    );
  }
}

class _ThreadMenu extends StatelessWidget {
  const _ThreadMenu({required this.header});

  final SessionHeader header;

  SessionState get _state => header.state;

  List<RowAction?> _actions(BuildContext context) {
    final thread = _state.thread;
    final listed = thread.listed;
    if (listed == null) {
      return [
        RowAction('Rename thread', () => thread.renaming.value = true),
        RowAction(
          'Copy thread ID',
          () => unawaited(
            Clipboard.setData(ClipboardData(text: thread.session?.id ?? '')),
          ),
        ),
      ];
    }
    return ThreadMenu(
      context: context,
      state: _state,
      listed: listed,
      now: _state.clock(),
      shown: true,
      onShow: null,
      onMove: header.onMove,
    ).headerActions(
      onFind: header.onFind,
      onNewThread: header.onNewThread,
      onProjectSettings: header.onProjectSettings,
    );
  }

  @override
  Widget build(BuildContext context) => GitStatusBuilder(
    state: _state,
    builder: (git) => ListenableBuilder(
      listenable: Listenable.merge([
        git.running,
        _state.thread.status,
        _state.recent,
        _state.snoozePresets,
      ]),
      builder: (context, _) {
        final initialize = gitInitOffer(_state, git);
        final actions = [
          ..._actions(context),
          if (initialize.offered) ...[
            null,
            RowAction(
              'Initialize Git',
              () => unawaited(git.initialize()),
              icon: LucideIcons.gitBranchPlus,
              enabled: initialize.blocked == null,
              disabledReason: initialize.blocked,
            ),
          ],
        ];
        return MenuButton<RowAction>(
          icon: LucideIcons.chevronDown,
          tooltip: 'Thread menu',
          entries: (choose) => menuEntries(actions, choose),
          onSelected: (action) => action.onSelected(),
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
