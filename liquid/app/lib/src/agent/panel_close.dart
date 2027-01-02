import 'dart:async';

import 'package:flutter/material.dart';

import '../confirm.dart';
import '../terminal/thread_terminal.dart' show terminalLabel;
import 'panel_tabs.dart';
import 'right_panels.dart';

void closePanelTabs(
  BuildContext context,
  RightPanels panels,
  List<String> ids, {
  required VoidCallback onClosed,
}) {
  final tabs = panels.tabs;
  Iterable<PanelTab> closing() => tabs.all.where((tab) => ids.contains(tab.id));
  final ends = [
    for (final tab in closing())
      if (tab is TerminalPanelTab) ...tab.terminals,
  ];
  if (!panels.canClose(ends)) return;
  _confirm(context, panels, ends, () async {
    if (!identical(tabs, panels.tabs) || !panels.canClose(ends)) return;
    if (ends.isNotEmpty) {
      final results = await Future.wait(ends.map(panels.closeTerminal));
      if (!context.mounted ||
          results.contains(false) ||
          !identical(tabs, panels.tabs)) {
        return;
      }
    }
    final closed = closing().where((tab) => tab is! TerminalPanelTab).toList();
    tabs.close(closed.map((tab) => tab.id));
    panels.release(closed);
    onClosed();
  });
}

void closePanelTerminal(
  BuildContext context,
  RightPanels panels,
  String id, {
  required VoidCallback onClosed,
}) {
  final tabs = panels.tabs;
  if (!panels.canClose([id])) return;
  _confirm(context, panels, [id], () async {
    if (!identical(tabs, panels.tabs) || !panels.canClose([id])) return;
    if (await panels.closeTerminal(id) && context.mounted) onClosed();
  });
}

void _confirm(
  BuildContext context,
  RightPanels panels,
  List<String> ids,
  VoidCallback close,
) {
  if (ids.isEmpty || !panels.chatSettings.value.confirmTerminalClose) {
    return close();
  }
  final names = [for (final id in ids) '"${terminalLabel(id)}"'];
  final one = ids.length == 1;
  unawaited(
    confirmDanger(
      context,
      title: one
          ? 'Close terminal ${names.single}?'
          : 'Close ${ids.length} terminals?',
      action: one ? 'Close terminal' : 'Close terminals',
      text: one
          ? 'This stops the running process and clears its history.'
          : 'This stops their running processes and clears their '
                'histories: ${names.join(', ')}.',
    ).then((confirmed) {
      if (confirmed) close();
    }),
  );
}
