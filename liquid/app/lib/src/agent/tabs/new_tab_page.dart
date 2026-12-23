import 'dart:async';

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

class const NewTabPage({
  super.key,
  required final SessionState? session,
  required final WorkspaceState? workspace,
  required final VoidCallback onNewPage,
  required final VoidCallback onNewThread,
  required final VoidCallback onSearch,
  required final ValueChanged<HostThread> onThread,
}) extends StatefulWidget {
  @override
  State<NewTabPage> createState() => _NewTabPageState();
}

class _NewTabPageState() extends State<NewTabPage> {
  @override
  void initState() {
    super.initState();
    unawaited(widget.workspace?.findRecentRows());
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: .merge([
      widget.workspace?.areas,
      widget.workspace?.recent,
      widget.workspace?.rowPages,
      widget.workspace?.templates.changed,
      widget.session?.recent,
      widget.session?.agents.list,
    ]),
    builder: (context, _) => Center(
      child: SingleChildScrollView(
        padding: const .all(WsMetrics.space7),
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
      crossAxisAlignment: .stretch,
      children: [
        if (widget.workspace != null)
          _Entry(
            icon: icon(LucideIcons.filePlus),
            label: 'New Page',
            keys: keys.label(.newPage),
            onOpen: widget.onNewPage,
          ),
        if (widget.session != null)
          _Entry(
            icon: icon(LucideIcons.messageSquarePlus),
            label: 'New thread',
            keys: keys.label(.newSession),
            onOpen: widget.onNewThread,
          ),
        if (widget.workspace != null)
          _Entry(
            icon: icon(LucideIcons.search),
            label: 'Search…',
            keys: keys.label(.commandCenter),
            onOpen: widget.onSearch,
          ),
        if ((widget.workspace, widget.workspace?.shownArea) case (
          final workspace?,
          final area?,
        ))
          ..._section(context, 'Start in ${workspace.areaName(area)} with', [
            Padding(
              padding: const .symmetric(horizontal: WsMetrics.space4),
              child: StartChoices(
                state: workspace,
                area: area,
                sessions: widget.session,
              ),
            ),
          ]),
        ..._section(context, 'Recent Pages', _pages(icon)),
        ..._section(context, 'Recent threads', _threads(icon)),
      ],
    );
  }

  List<Widget> _pages(Icon Function(IconData glyph) icon) {
    final workspace = widget.workspace;
    if (workspace == null) return const [];
    return [
      for (final page
          in workspace.recent.value
              .where((page) => workspace.areaOfPage(page) != null)
              .take(_shownRecent))
        _Entry(
          icon: workspace.rowPages[page] == null
              ? PageIcon(workspace.iconOf(page))
              : icon(LucideIcons.fileText),
          label: titled(workspace.titleOf(page)),
          onOpen: () => workspace.openPageById(page),
        ),
    ];
  }

  List<Widget> _threads(Icon Function(IconData glyph) icon) => [
    if (widget.session case final session?)
      for (final listed in sidebarThreads(session).take(_shownRecent))
        _Entry(
          icon: icon(LucideIcons.messagesSquare),
          label: listed.thread.title,
          onOpen: () => widget.onThread(listed),
        ),
  ];

  List<Widget> _section(
    BuildContext context,
    String title,
    List<Widget> entries,
  ) => [
    if (entries.isNotEmpty) ...[
      Padding(
        padding: const .fromSTEB(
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

class const _Entry({
  required final Widget icon,
  required final String label,
  required final VoidCallback onOpen,
  final String keys = '',
}) extends StatelessWidget {
  static const _shape = RoundedRectangleBorder(
    borderRadius: .all(.circular(WsMetrics.radius)),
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
          padding: const .symmetric(horizontal: WsMetrics.space4),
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
                  overflow: .ellipsis,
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

class const WaitingThread({
  super.key,
  required final String title,
  required final String text,
  required final VoidCallback onHosts,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Center(
      child: Column(
        mainAxisSize: .min,
        spacing: WsMetrics.space4,
        children: [
          Text(
            title,
            style: TextStyle(color: ws.text, fontWeight: WsMetrics.fwSemibold),
          ),
          Text(
            text,
            textAlign: .center,
            style: TextStyle(color: ws.textMuted),
          ),
          SecondaryButton(label: 'Agent hosts', onPressed: onHosts),
        ],
      ),
    );
  }
}
