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
import 'session_card_area.dart';

class const TerminalPanel({
  super.key,
  required final TerminalPanelTab tab,
  required final ThreadTerminals terminals,
  required final ValueChanged<String> onActive,
  required final VoidCallback onNew,
  required final ValueChanged<Axis> onSplit,
  required final ValueChanged<String> onClose,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => CallbackShortcuts(
    bindings: Keymap.of(context).bind({
      .splitTerminal: () => onSplit(.horizontal),
      .splitTerminalVertically: () => onSplit(.vertical),
      .newTerminal: onNew,
      .goBack: () {},
      .goForward: () {},
    }),
    child: Row(
      crossAxisAlignment: .stretch,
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
            crossAxisAlignment: .stretch,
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
            listenable: .merge(finds),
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
        mainAxisSize: .min,
        children: [
          split(.horizontal, LucideIcons.columns2, 'Horizontally'),
          split(.vertical, LucideIcons.rows2, 'Vertically'),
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

class const _TerminalList({
  required final TerminalPanelTab tab,
  required final ValueChanged<String> onActive,
  required final ValueChanged<String> onClose,
}) extends StatelessWidget {
  static const _width = 144.0;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final beside = tab.split == .horizontal;
    return Container(
      width: _width,
      padding: const .all(WsMetrics.space2),
      decoration: BoxDecoration(
        border: Border(left: BorderSide(color: ws.border)),
      ),
      child: Column(
        crossAxisAlignment: .stretch,
        children: [
          Padding(
            padding: const .all(WsMetrics.space2),
            child: Row(
              spacing: WsMetrics.space2,
              children: [
                SmallIcon(
                  beside ? LucideIcons.columns2 : LucideIcons.rows2,
                  ws.textMuted,
                ),
                Expanded(
                  child: OneLine(
                    beside ? 'Side by side' : 'Stacked',
                    smallStyle(ws.textMuted),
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
                          padding: const .all(WsMetrics.space2),
                          child: OneLine(
                            terminalLabel(id),
                            smallStyle(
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

class const _Pane({required final ThreadTerminal terminal})
    extends StatefulWidget {
  @override
  State<_Pane> createState() => _PaneState();
}

class _PaneState() extends State<_Pane> {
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

  static final _terminalKeys = {
    LogicalKeyboardKey.keyC,
    LogicalKeyboardKey.keyV,
    LogicalKeyboardKey.keyA,
    LogicalKeyboardKey.keyK,
  };

  bool _forLiquid(KeyEvent event) {
    if (event.logicalKey == .escape) {
      return context.findAncestorWidgetOfExactType<SessionCardArea>()?.over ==
          true;
    }
    final keys = HardwareKeyboard.instance;
    if (!controlLeads) return keys.isMetaPressed;
    return event.logicalKey == .f11 ||
        Keymap.of(context).pressed(event, .terminal) ||
        keys.isControlPressed &&
            (keys.isAltPressed ||
                keys.isShiftPressed &&
                    !_terminalKeys.contains(event.logicalKey));
  }

  KeyEventResult _shortcutsFirst(FocusNode node, KeyEvent event) {
    if (!_forLiquid(event)) return .ignored;
    for (final above in node.ancestors) {
      if (above.parent == _around) continue;
      final result = above.onKeyEvent?.call(above, event);
      if (result != null && result != .ignored) return result;
    }
    return .ignored;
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
              listenable: .merge([terminal.finding, search]),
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
