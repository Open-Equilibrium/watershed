import 'dart:async';

import 'package:flterm/flterm.dart' show TerminalView;
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../controls.dart';
import '../shortcuts/keymap.dart';
import '../terminal/terminal_theme.dart';
import '../terminal/thread_terminal.dart';
import '../terminal/thread_terminals.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/document_find.dart';
import 'panel_tabs.dart';

class TerminalPanel extends StatelessWidget {
  const TerminalPanel({
    super.key,
    required this.tab,
    required this.terminals,
    required this.onActive,
    required this.onNew,
    required this.onSplit,
    required this.onClose,
  });

  final TerminalPanelTab tab;
  final ThreadTerminals terminals;
  final ValueChanged<String> onActive;
  final VoidCallback onNew;
  final ValueChanged<Axis> onSplit;
  final ValueChanged<String> onClose;

  @override
  Widget build(BuildContext context) => CallbackShortcuts(
    bindings: Keymap.of(context).bind({
      Command.splitTerminal: () => onSplit(Axis.horizontal),
      Command.splitTerminalVertically: () => onSplit(Axis.vertical),
      Command.newTerminal: onNew,
      Command.goBack: () {},
      Command.goForward: () {},
    }),
    child: Row(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Expanded(child: _panes(context)),
        if (tab.terminals.length > 1)
          _TerminalList(tab: tab, onActive: onActive, onClose: onClose),
      ],
    ),
  );

  Widget _panes(BuildContext context) {
    final finds = [for (final id in tab.terminals) terminals.of(id).finding];
    return Stack(
      children: [
        Positioned.fill(
          child: Flex(
            direction: tab.split,
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              for (final id in tab.terminals)
                Expanded(
                  key: ValueKey(id),
                  child: Listener(
                    onPointerDown: (_) {
                      if (id != tab.active) onActive(id);
                    },
                    child: _Pane(terminal: terminals.of(id)),
                  ),
                ),
            ],
          ),
        ),
        Positioned(
          top: WsMetrics.space2,
          right: WsMetrics.space3,
          child: ListenableBuilder(
            listenable: Listenable.merge(finds),
            builder: (context, buttons) => finds.any((find) => find.value)
                ? const SizedBox.shrink()
                : buttons!,
            child: _buttons(context),
          ),
        ),
      ],
    );
  }

  Widget _buttons(BuildContext context) {
    final ws = context.ws;
    Widget split(Axis axis, IconData icon, String name) {
      final label = 'Split Terminal $name';
      const full = '(max ${TerminalPanelTab.max} per group)';
      return LiquidIconButton(
        icon: icon,
        tooltip: label,
        disabledReason: '$label $full',
        onPressed: tab.full ? null : () => onSplit(axis),
      );
    }

    return DecoratedBox(
      decoration: roundedBox(ws.surface, border: ws.border),
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          split(Axis.horizontal, LucideIcons.columns2, 'Horizontally'),
          split(Axis.vertical, LucideIcons.rows2, 'Vertically'),
          LiquidIconButton(
            key: const Key('new terminal'),
            icon: LucideIcons.plus,
            tooltip: 'New Terminal',
            onPressed: onNew,
          ),
          LiquidIconButton(
            icon: LucideIcons.trash,
            tooltip: 'Close Terminal',
            onPressed: () => onClose(tab.active),
          ),
        ],
      ),
    );
  }
}

class _TerminalList extends StatelessWidget {
  const _TerminalList({
    required this.tab,
    required this.onActive,
    required this.onClose,
  });

  static const _width = 144.0;

  final TerminalPanelTab tab;
  final ValueChanged<String> onActive;
  final ValueChanged<String> onClose;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final beside = tab.split == Axis.horizontal;
    return Container(
      width: _width,
      padding: const EdgeInsets.all(WsMetrics.space2),
      decoration: BoxDecoration(
        border: Border(left: BorderSide(color: ws.border)),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Padding(
            padding: const EdgeInsets.all(WsMetrics.space2),
            child: Row(
              spacing: WsMetrics.space2,
              children: [
                Icon(
                  beside ? LucideIcons.columns2 : LucideIcons.rows2,
                  size: WsMetrics.iconSm,
                  color: ws.textMuted,
                ),
                Expanded(
                  child: Text(
                    beside ? 'Side by side' : 'Stacked',
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: smallStyle(ws.textMuted),
                  ),
                ),
                Text(
                  '${tab.terminals.length}',
                  style: smallStyle(ws.textFaint),
                ),
              ],
            ),
          ),
          for (final id in tab.terminals)
            DecoratedBox(
              decoration: roundedBox(
                id == tab.active ? ws.selected : Colors.transparent,
              ),
              child: Row(
                children: [
                  Expanded(
                    child: ChromeButton(
                      label: terminalLabel(id),
                      selected: id == tab.active,
                      onPressed: () => onActive(id),
                      builder: (context, over, focused) => FocusRing(
                        shown: focused,
                        shape: const RoundedRectangleBorder(),
                        child: Padding(
                          padding: const EdgeInsets.all(WsMetrics.space2),
                          child: Text(
                            terminalLabel(id),
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                            style: smallStyle(
                              over || id == tab.active ? ws.text : ws.textMuted,
                            ),
                          ),
                        ),
                      ),
                    ),
                  ),
                  LiquidIconButton(
                    icon: LucideIcons.x,
                    tooltip: 'Close ${terminalLabel(id)}',
                    onPressed: () => onClose(id),
                  ),
                ],
              ),
            ),
        ],
      ),
    );
  }
}

class _Pane extends StatefulWidget {
  const _Pane({required this.terminal});

  final ThreadTerminal terminal;

  @override
  State<_Pane> createState() => _PaneState();
}

class _PaneState extends State<_Pane> {
  final _around = FocusNode(
    debugLabel: 'around terminal',
    canRequestFocus: false,
    skipTraversal: true,
  );

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _follow(shown: Visibility.of(context));
  }

  @override
  void didUpdateWidget(_Pane old) {
    super.didUpdateWidget(old);
    if (identical(old.terminal, widget.terminal)) return;
    old.terminal.detach();
    _follow(shown: Visibility.of(context));
  }

  void _follow({required bool shown}) {
    widget.terminal.focus.onKeyEvent = _shortcutsFirst;
    shown ? unawaited(widget.terminal.attach()) : widget.terminal.detach();
  }

  KeyEventResult _shortcutsFirst(FocusNode node, KeyEvent event) {
    if (!HardwareKeyboard.instance.isMetaPressed) return KeyEventResult.ignored;
    for (final above in node.ancestors) {
      if (above.parent == _around) continue;
      final result = above.onKeyEvent?.call(above, event);
      if (result != null && result != KeyEventResult.ignored) return result;
    }
    return KeyEventResult.ignored;
  }

  @override
  void dispose() {
    widget.terminal.detach();
    _around.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final terminal = widget.terminal;
    final search = terminal.controller.search;
    return CallbackShortcuts(
      bindings: Fixed.findInTerminal.bind([
        () => terminal.finding.value = true,
      ]),
      child: Stack(
        children: [
          Positioned.fill(
            child: Focus(
              focusNode: _around,
              child: TerminalView(
                controller: terminal.controller,
                focusNode: terminal.focus,
                theme: liquidTerminalTheme(context.ws, context.look),
              ),
            ),
          ),
          Positioned(
            top: WsMetrics.space2,
            right: WsMetrics.space2,
            child: ListenableBuilder(
              listenable: Listenable.merge([terminal.finding, search]),
              builder: (context, _) => terminal.finding.value
                  ? DocumentFind(
                      hint: 'Find in terminal',
                      closeTooltip: 'Close find',
                      autofocus: true,
                      matches: search.query == null ? 0 : search.totalMatches,
                      label: terminal.findLabel,
                      onQuery: terminal.find,
                      onStep: terminal.stepFind,
                      onClose: terminal.closeFind,
                    )
                  : const SizedBox.shrink(),
            ),
          ),
        ],
      ),
    );
  }
}
