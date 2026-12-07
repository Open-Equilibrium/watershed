import 'dart:async';

import 'package:flterm/flterm.dart' show TerminalView;
import 'package:flutter/material.dart';

import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'terminal_theme.dart';
import 'thread_terminal.dart';
import 'thread_terminals.dart';

/// The Terminal tab of the right panel: a tab per terminal, then the active terminal's view.
class TerminalPanel extends StatelessWidget {
  const TerminalPanel({super.key, required this.terminals});

  final ThreadTerminals terminals;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: terminals,
    builder: (context, _) {
      final active = terminals.active;
      return Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          _Tabs(terminals: terminals),
          Expanded(
            child: active == null
                ? const SizedBox.shrink()
                : TerminalView(
                    key: ValueKey(active.id),
                    controller: active.controller,
                    theme: liquidTerminalTheme(context.ws),
                    autofocus: true,
                  ),
          ),
        ],
      );
    },
  );
}

class _Tabs extends StatelessWidget {
  const _Tabs({required this.terminals});

  final ThreadTerminals terminals;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Container(
      height: 38,
      padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space2),
      decoration: BoxDecoration(
        border: Border(bottom: BorderSide(color: ws.border)),
      ),
      child: Row(
        children: [
          Expanded(
            child: SingleChildScrollView(
              scrollDirection: Axis.horizontal,
              child: Row(
                children: [
                  for (final terminal in terminals.terminals)
                    _Tab(terminal: terminal, terminals: terminals),
                ],
              ),
            ),
          ),
          _IconAction(
            key: const Key('new terminal'),
            tooltip: terminals.full
                ? 'New Terminal (max ${ThreadTerminals.max} per group)'
                : 'New Terminal',
            icon: LucideIcons.plus,
            onPressed: terminals.full ? null : () => unawaited(terminals.add()),
          ),
        ],
      ),
    );
  }
}

class _Tab extends StatelessWidget {
  const _Tab({required this.terminal, required this.terminals});

  final ThreadTerminal terminal;
  final ThreadTerminals terminals;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final selected = identical(terminals.active, terminal);
    return Semantics(
      selected: selected,
      inMutuallyExclusiveGroup: true,
      child: Container(
        decoration: BoxDecoration(
          border: Border(
            bottom: BorderSide(
              color: selected ? ws.accent : Colors.transparent,
              width: 2,
            ),
          ),
        ),
        child: Row(
          mainAxisSize: MainAxisSize.min,
          children: [
            InkWell(
              key: Key('terminal tab ${terminal.id}'),
              onTap: () => terminals.select(terminal),
              child: Padding(
                padding: const EdgeInsets.symmetric(
                  horizontal: WsMetrics.space3,
                ),
                child: Text(
                  terminal.label,
                  style: TextStyle(
                    color: selected ? ws.accent : ws.textMuted,
                    fontWeight: WsMetrics.fwMedium,
                  ),
                ),
              ),
            ),
            _IconAction(
              tooltip: 'Close Terminal',
              icon: LucideIcons.x,
              onPressed: () => unawaited(terminals.close(terminal)),
            ),
          ],
        ),
      ),
    );
  }
}

/// The shared icon button: 28 points square with a 16 px icon (design guidelines).
class _IconAction extends StatelessWidget {
  const _IconAction({
    super.key,
    required this.tooltip,
    required this.icon,
    required this.onPressed,
  });

  final String tooltip;
  final IconData icon;
  final VoidCallback? onPressed;

  @override
  Widget build(BuildContext context) => IconButton(
    tooltip: tooltip,
    icon: Icon(icon, size: 16, color: context.ws.textMuted),
    constraints: const BoxConstraints.tightFor(width: 28, height: 28),
    padding: EdgeInsets.zero,
    onPressed: onPressed,
  );
}
