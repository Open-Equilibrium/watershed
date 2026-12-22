import 'dart:async';

import 'package:flterm/flterm.dart' show TerminalView;
import 'package:flutter/material.dart';

import '../agent/chat_settings.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/confirm_danger.dart';
import 'terminal_theme.dart';
import 'thread_terminal.dart';
import 'thread_terminals.dart';

class TerminalPanel extends StatelessWidget {
  const TerminalPanel({super.key, required this.terminals, this.settings});

  final ChatSettingsController? settings;

  final ThreadTerminals terminals;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: terminals,
    builder: (context, _) {
      final active = terminals.active;
      return Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          _Tabs(terminals: terminals, settings: settings),
          Expanded(
            child: active == null
                ? const SizedBox.shrink()
                : TerminalView(
                    key: ValueKey(active.id),
                    controller: active.controller,
                    theme: liquidTerminalTheme(context.ws, context.look),
                    autofocus: true,
                  ),
          ),
        ],
      );
    },
  );
}

class _Tabs extends StatelessWidget {
  const _Tabs({required this.terminals, required this.settings});

  final ThreadTerminals terminals;
  final ChatSettingsController? settings;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Container(
      height: 38,
      padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space2),
      decoration: ruledBox(ws),
      child: Row(
        children: [
          Expanded(
            child: SingleChildScrollView(
              scrollDirection: Axis.horizontal,
              child: Row(
                children: [
                  for (final terminal in terminals.terminals)
                    _Tab(
                      terminal: terminal,
                      terminals: terminals,
                      settings: settings,
                    ),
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
  const _Tab({
    required this.terminal,
    required this.terminals,
    required this.settings,
  });

  final ThreadTerminal terminal;
  final ThreadTerminals terminals;
  final ChatSettingsController? settings;

  Future<void> _close(BuildContext context) async {
    if ((settings?.value.confirmTerminalClose ?? true) &&
        !await confirmDanger(
          context,
          title: 'Close terminal “${terminal.label}”?',
          action: 'Close terminal',
          text: 'This stops the running process and clears its history.',
        )) {
      return;
    }
    await terminals.close(terminal);
  }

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
              onPressed: () => unawaited(_close(context)),
            ),
          ],
        ),
      ),
    );
  }
}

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
