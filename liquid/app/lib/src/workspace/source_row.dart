part of 'explorer.dart';

class _SourceRow extends StatelessWidget {
  const _SourceRow({
    super.key,
    required this.name,
    required this.icon,
    required this.depth,
    required this.folder,
    required this.expanded,
    required this.selected,
    required this.onOpen,
    required this.onToggle,
    this.drag,
    this.onDropped,
    this.note,
    this.kind,
    this.menu,
  });

  final String name;
  final IconData icon;
  final int depth;
  final bool folder;
  final bool expanded;
  final bool selected;
  final VoidCallback onOpen;
  final VoidCallback onToggle;
  final _RowDrag? drag;
  final ValueChanged<_RowDrag>? onDropped;
  final String? note;
  final String? kind;
  final Widget? menu;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final kind = this.kind;
    Widget row = _RowShell(
      selected: selected,
      onOpen: onOpen,
      depth: depth,
      controls: menu == null ? 0 : WsMetrics.rowMenu,
      children: [
        SizedBox(
          width: 12,
          child: folder
              ? Semantics(
                  label: expanded ? 'Collapse' : 'Expand',
                  button: true,
                  child: InkWell(
                    key: const Key('source disclosure'),
                    onTap: onToggle,
                    borderRadius: BorderRadius.circular(WsMetrics.radius),
                    child: Icon(
                      expanded
                          ? LucideIcons.chevronDown
                          : LucideIcons.chevronRight,
                      size: 11,
                      color: ws.textFaint,
                    ),
                  ),
                )
              : null,
        ),
        const SizedBox(width: WsMetrics.space2),
        SizedBox(
          width: 18,
          child: Icon(icon, size: WsMetrics.iconSm, color: ws.textFaint),
        ),
        const SizedBox(width: WsMetrics.space3),
        Expanded(
          child: ExcludeSemantics(
            excluding: kind != null,
            child: Text(
              name,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: _rowText(context, selected: selected),
            ),
          ),
        ),
        if (note case final note?)
          Flexible(
            child: ExcludeSemantics(
              excluding: kind != null,
              child: Text(
                note,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: TextStyle(
                  color: ws.warning,
                  fontSize: WsMetrics.fsCompact,
                ),
              ),
            ),
          ),
        ?menu,
      ],
    );
    if (kind != null) {
      row = Semantics(
        container: true,
        explicitChildNodes: true,
        label: [
          name,
          kind,
          if (folder) expanded ? 'expanded' : 'collapsed',
          if (note != null) 'can’t refresh',
        ].join(', '),
        child: row,
      );
    }
    final drag = this.drag;
    final onDropped = this.onDropped;
    if (drag == null || onDropped == null) return row;
    return _DropTarget(
      inside: false,
      accepts: (dragged) => !dragged.page && dragged.id != drag.id,
      onDropped: onDropped,
      child: Draggable<_RowDrag>(
        data: drag,
        feedback: _DragFeedback(name: name),
        childWhenDragging: Opacity(opacity: 0.4, child: row),
        child: row,
      ),
    );
  }
}

class _RepositorySourceRow extends StatefulWidget {
  const _RepositorySourceRow({
    super.key,
    required this.state,
    required this.sessions,
    required this.area,
    required this.source,
    required this.depth,
    required this.expanded,
    required this.onToggle,
  });

  final WorkspaceState state;
  final SessionState? sessions;
  final String area;
  final BridgeSource source;
  final int depth;
  final bool expanded;
  final VoidCallback onToggle;

  @override
  State<_RepositorySourceRow> createState() => _RepositorySourceRowState();
}

class _RepositorySourceRowState extends State<_RepositorySourceRow> {
  List<CheckoutHost>? _hosts;
  String? _readThrough;
  var _loading = false;

  Future<void> _load() async {
    final sessions = widget.sessions;
    final repository = widget.source.repository;
    if (_loading || sessions == null || repository == null) return;
    _loading = true;
    final (hosts, readThrough) = await (
      checkoutHostsOf(sessions, repository),
      widget.state.workspace.readThrough(sourceId: widget.source.id),
    ).wait;
    if (!mounted) return;
    setState(() {
      _hosts = hosts;
      _readThrough =
          readThrough ?? sessions.environmentOf(sessions.viewAddress);
      _loading = false;
    });
  }

  void _readThroughOn(CheckoutHost host) {
    setState(() => _readThrough = host.environment);
    unawaited(widget.state.setReadThrough(widget.source.id, host.environment));
  }

  List<RowAction?> _actions(BuildContext context) {
    final source = widget.source;
    final repository = source.repository!;
    final sessions = widget.sessions;
    final open = OpenPage.ofSource(widget.area, source.id, source.kind);
    final hosts = _hosts;
    return [
      RowAction('Refresh', () {
        widget.state.reread(source.id);
        unawaited(widget.state.repositoryLists.refresh(source.id));
      }),
      if (sessions != null) ...[
        RowAction(
          'Open on GitHub',
          () => unawaited(
            openInBrowser(
              sessions,
              'https://github.com/${repository.owner}/${repository.name}',
            ),
          ),
        ),
        RowAction.submenu('Read through', [
          if (hosts == null)
            const RowAction('Loading…', _noAction, enabled: false)
          else if (hosts.isEmpty)
            const RowAction(
              'No agent host has a checkout',
              _noAction,
              enabled: false,
            )
          else
            for (final host in hosts)
              RowAction(
                host.name,
                () => _readThroughOn(host),
                checked: host.environment == _readThrough,
              ),
        ]),
        RowAction(
          'Change repository…',
          () => unawaited(
            changeRepositoryOf(
              context,
              sessions: sessions,
              workspace: widget.state,
              open: open,
            ),
          ),
        ),
      ],
      null,
      RowAction(
        'Remove Source…',
        () => unawaited(removeRepositorySource(context, widget.state, open)),
        danger: true,
      ),
    ];
  }

  @override
  Widget build(BuildContext context) => RowMenu(
    actions: _actions(context),
    builder: (context, menu, shown) {
      if (shown && _hosts == null) unawaited(_load());
      return _SourceRow(
        name: widget.source.name,
        icon: LucideIcons.folderGit,
        depth: widget.depth,
        folder: true,
        expanded: widget.expanded,
        selected: false,
        note: widget.state.repositoryLists.stuck(widget.source.id)
            ? 'Can’t refresh'
            : null,
        kind: 'GitHub repository',
        onOpen: widget.onToggle,
        onToggle: widget.onToggle,
        menu: menu,
      );
    },
  );
}

void _noAction() {}

List<Widget> repositoryListRows({
  required String area,
  required BridgeSource source,
  required int depth,
  required OpenPage? opened,
  required ValueChanged<OpenPage> open,
}) => [
  for (final (list, name, icon) in [
    (
      BridgeSourceList.pullRequests,
      'Pull requests',
      LucideIcons.gitPullRequest,
    ),
    (BridgeSourceList.issues, 'Issues', LucideIcons.circleDot),
    (BridgeSourceList.branches, 'Branches', LucideIcons.gitBranch),
  ])
    _SourceRow(
      key: ValueKey('${source.id}/${list.name}'),
      name: name,
      icon: icon,
      depth: depth,
      folder: false,
      expanded: false,
      selected: opened?.source == source.id && opened?.list == list,
      onOpen: () => open(OpenPage.repository(area, source.id, list)),
      onToggle: () {},
    ),
];
