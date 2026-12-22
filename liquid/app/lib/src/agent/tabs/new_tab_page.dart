import 'package:flutter/material.dart';

import '../../controls.dart';
import '../../session/session_state.dart';
import '../../shortcuts/keymap.dart';
import '../../theme/icons.dart';
import '../../theme/theme.dart';
import '../../theme/tokens.g.dart';
import '../../workspace/lookup.dart';
import '../../workspace/page_icon.dart';
import '../../workspace/start_choices.dart';
import '../../workspace/workspace_state.dart';
import '../threads_section.dart' show sidebarThreads;

const _shownRecent = 5;
const _newTabWidth = 520.0;

class NewTabPage extends StatelessWidget {
  const NewTabPage({
    super.key,
    required this.session,
    required this.workspace,
    required this.onNewPage,
    required this.onNewThread,
    required this.onSearch,
    required this.onThread,
  });

  final SessionState? session;
  final WorkspaceState? workspace;
  final VoidCallback onNewPage;
  final VoidCallback onNewThread;
  final VoidCallback onSearch;
  final ValueChanged<HostThread> onThread;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: Listenable.merge([
      workspace?.areas,
      workspace?.recent,
      workspace?.templates.changed,
      session?.recent,
      session?.agents.list,
    ]),
    builder: (context, _) => Center(
      child: SingleChildScrollView(
        padding: const EdgeInsets.all(WsMetrics.space7),
        child: SizedBox(width: _newTabWidth, child: _list(context)),
      ),
    ),
  );

  Widget _list(BuildContext context) {
    final ws = context.ws;
    final keys = Keymap.of(context);
    Icon icon(IconData glyph) =>
        Icon(glyph, size: WsMetrics.iconSm, color: ws.textMuted);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        if (workspace != null)
          _Entry(
            icon: icon(LucideIcons.filePlus),
            label: 'New Page',
            keys: keys.label(Command.newPage),
            onOpen: onNewPage,
          ),
        if (session != null)
          _Entry(
            icon: icon(LucideIcons.messageSquarePlus),
            label: 'New thread',
            keys: keys.label(Command.newSession),
            onOpen: onNewThread,
          ),
        if (workspace != null)
          _Entry(
            icon: icon(LucideIcons.search),
            label: 'Search…',
            keys: keys.label(Command.commandCenter),
            onOpen: onSearch,
          ),
        if ((workspace, workspace?.shownArea) case (
          final workspace?,
          final area?,
        ))
          ..._section(context, 'Start in ${workspace.areaName(area)} with', [
            Padding(
              padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space4),
              child: StartChoices(
                state: workspace,
                area: area,
                sessions: session,
              ),
            ),
          ]),
        ..._section(context, 'Recent Pages', _pages()),
        ..._section(context, 'Recent threads', _threads(icon)),
      ],
    );
  }

  List<Widget> _pages() {
    final workspace = this.workspace;
    if (workspace == null) return const [];
    return [
      for (final page
          in workspace.recent.value
              .where((page) => workspace.areaOfPage(page) != null)
              .take(_shownRecent))
        _Entry(
          icon: PageIcon(workspace.iconOf(page)),
          label: titled(workspace.titleOf(page)),
          onOpen: () => workspace.openPageById(page),
        ),
    ];
  }

  List<Widget> _threads(Icon Function(IconData glyph) icon) => [
    if (session case final session?)
      for (final listed in sidebarThreads(session).take(_shownRecent))
        _Entry(
          icon: icon(LucideIcons.messagesSquare),
          label: listed.thread.title,
          onOpen: () => onThread(listed),
        ),
  ];

  List<Widget> _section(
    BuildContext context,
    String title,
    List<Widget> entries,
  ) => [
    if (entries.isNotEmpty) ...[
      Padding(
        padding: const EdgeInsetsDirectional.fromSTEB(
          WsMetrics.space4,
          WsMetrics.space6,
          WsMetrics.space4,
          WsMetrics.space1,
        ),
        child: Text(
          title,
          style: smallStyle(context.ws.textMuted, WsMetrics.fwSemibold),
        ),
      ),
      ...entries,
    ],
  ];
}

class _Entry extends StatelessWidget {
  const _Entry({
    required this.icon,
    required this.label,
    required this.onOpen,
    this.keys = '',
  });

  final Widget icon;
  final String label;
  final String keys;
  final VoidCallback onOpen;

  static const _shape = RoundedRectangleBorder(
    borderRadius: BorderRadius.all(Radius.circular(WsMetrics.radius)),
  );

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return ChromeButton(
      label: label,
      onPressed: onOpen,
      builder: (context, hovered, focused) => FocusRing(
        shown: focused,
        shape: _shape,
        child: Container(
          height: WsMetrics.rowSide,
          padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space4),
          decoration: ShapeDecoration(
            shape: _shape,
            color: hovered ? ws.hoverCard : null,
          ),
          child: Row(
            children: [
              SizedBox(
                width: WsMetrics.iconMd,
                child: Center(child: icon),
              ),
              const SizedBox(width: WsMetrics.space3),
              Expanded(
                child: Text(
                  label,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: TextStyle(color: ws.text),
                ),
              ),
              if (keys.isNotEmpty) Text(keys, style: smallStyle(ws.textFaint)),
            ],
          ),
        ),
      ),
    );
  }
}

class WaitingThread extends StatelessWidget {
  const WaitingThread({
    super.key,
    required this.title,
    required this.text,
    required this.onHosts,
  });

  final String title;
  final String text;
  final VoidCallback onHosts;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Center(
      child: Column(
        mainAxisSize: MainAxisSize.min,
        spacing: WsMetrics.space4,
        children: [
          Text(
            title,
            style: TextStyle(color: ws.text, fontWeight: WsMetrics.fwSemibold),
          ),
          Text(
            text,
            textAlign: TextAlign.center,
            style: TextStyle(color: ws.textMuted),
          ),
          SecondaryButton(label: 'Agent hosts', onPressed: onHosts),
        ],
      ),
    );
  }
}
