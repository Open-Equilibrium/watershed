import 'dart:async';

import 'package:flutter/material.dart';

import '../../controls.dart';
import '../../menu.dart';
import '../../shortcuts/keymap.dart';
import '../../theme/icons.dart';
import '../../theme/theme.dart';
import '../../theme/tokens.g.dart';
import '../../workspace/page_icon.dart';
import '../agents_section.dart' show AgentIcon;
import 'open_tabs.dart';
import 'sliding_tabs.dart';
import 'tab_label.dart';

class TabStrip extends StatelessWidget {
  const TabStrip({
    super.key,
    required this.tabs,
    required this.shown,
    required this.onSelect,
    required this.onClose,
    required this.onNew,
    required this.onGo,
  });

  final OpenTabs tabs;
  final bool shown;
  final ValueChanged<OpenTab> onSelect;
  final ValueChanged<OpenTab> onClose;
  final VoidCallback onNew;
  final ValueChanged<int> onGo;

  void _move(OpenTab tab, int to) {
    final from = tabs.all.indexOf(tab);
    if (from >= 0 && from != to) tabs.move(from, to);
  }

  Future<void> _menu(BuildContext context, OpenTab tab, Offset at) async {
    final keys = Keymap.of(context);
    final chosen = await showContextMenu<VoidCallback>(
      context,
      at,
      (choose) => [
        MenuRow(
          label: 'Close',
          detail: keys.label(Command.closeTab),
          onTap: () => choose(() => onClose(tab)),
        ),
        if (tabs.all.length > 1)
          MenuRow(
            label: 'Close others',
            onTap: () => choose(() {
              onSelect(tab);
              tabs.closeOthers(tab);
            }),
          ),
        const MenuDivider(),
        MenuRow(
          label: Command.newTab.label,
          detail: keys.label(Command.newTab),
          onTap: () => choose(onNew),
        ),
        if (tabs.canReopen)
          MenuRow(
            label: Command.reopenTab.label,
            detail: keys.label(Command.reopenTab),
            onTap: () => choose(tabs.reopen),
          ),
      ],
    );
    chosen?.call();
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: tabs,
    builder: (context, _) => Row(
      children: [
        _go(context, -1),
        _go(context, 1),
        const SizedBox(width: WsMetrics.space2),
        Expanded(child: _tabs(context)),
      ],
    ),
  );

  Widget _go(BuildContext context, int by) {
    final back = by < 0;
    final command = back ? Command.goBack : Command.goForward;
    final keys = Keymap.of(context).label(command);
    return LiquidIconButton(
      icon: back ? LucideIcons.arrowLeft : LucideIcons.arrowRight,
      tooltip: keys.isEmpty ? command.label : '${command.label}  $keys',
      semanticsLabel: command.label,
      disabledReason: back
          ? 'Nothing was open before this in the tab.'
          : 'Nothing was open after this in the tab.',
      onPressed: tabs.canGo(by) ? () => onGo(by) : null,
    );
  }

  Widget _tabs(BuildContext context) => SlidingTabs<OpenTab>(
    all: tabs.all,
    selected: tabs.selected,
    shown: shown,
    joined: true,
    closesAlone: false,
    look: (tab) => (
      title: tab.label.title,
      address: false,
      preview: false,
      status: null,
      sound: null,
      icon: (context, selected) => _icon(context, tab.label, selected),
    ),
    onSelect: onSelect,
    onClose: onClose,
    onMove: _move,
    onMenu: (tab, at) => unawaited(_menu(context, tab, at)),
    trailing: LiquidIconButton(
      key: const Key('new tab'),
      icon: LucideIcons.plus,
      tooltip: Command.newTab.label,
      onPressed: onNew,
    ),
  );

  Widget _icon(BuildContext context, TabLabel label, bool selected) =>
      OverflowBox(
        maxWidth: 20,
        maxHeight: 20,
        child: Center(
          child: switch (label.agent) {
            final agent? => Transform.scale(
              scale: WsMetrics.iconMd / 20,
              child: AgentIcon(
                title: agent.isEmpty ? null : agent,
                icon: label.icon,
              ),
            ),
            null => PageIcon(
              label.icon,
              fallback: label.glyph,
              color: selected ? context.ws.textMuted : context.ws.textFaint,
            ),
          },
        ),
      );
}
