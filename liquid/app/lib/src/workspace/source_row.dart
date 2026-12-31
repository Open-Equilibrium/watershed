part of 'explorer.dart';

class const _SourceRow({
  super.key,
  required final String name,
  required final IconData icon,
  final int depth = 0,
  final bool folder = false,
  final bool expanded = false,
  final bool selected = false,
  required final VoidCallback? onOpen,
  final VoidCallback onToggle = _noAction,
  final _RowDrag? drag,
  final ValueChanged<_RowDrag>? onDropped,
  final String? note,
  final String? place,
  final String? kind,
  final Widget? menu,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final kind = this.kind;
    final drag = this.drag;
    Widget row = _RowShell(
      selected: selected,
      onOpen: onOpen,
      depth: depth,
      place: place,
      expanded: folder ? expanded : null,
      onToggle: onToggle,
      kind: drag == null ? null : "Source",
      title: name,
      source: true,
      icon: Stack(
        clipBehavior: .none,
        children: [
          Icon(icon, size: WsMetrics.iconSm, color: ws.textFaint),
          if (drag != null)
            Positioned(
              right: -1,
              bottom: -2,
              child: DecoratedBox(
                decoration: BoxDecoration(
                  shape: .circle,
                  color: ws.textMuted,
                  border: Border.all(color: ws.chrome),
                ),
                child: Icon(
                  LucideIcons.arrowUpRight,
                  size: 9,
                  color: ws.onAccent,
                ),
              ),
            ),
        ],
      ),
      children: [
        if (note case final note?)
          Flexible(
            child: ExcludeSemantics(
              excluding: kind != null,
              child: OneLine(note, compactStyle(ws.warning)),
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
    final onDropped = this.onDropped;
    if (drag == null || onDropped == null || place != null) return row;
    return _DropTarget(
      inside: false,
      refusal: "Nothing can go inside a Source.",
      accepts: (dragged) =>
          !dragged.favorite &&
          dragged.area == drag.area &&
          dragged.kind == .source &&
          dragged.id != drag.id,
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

class const _RepositorySourceRow({
  super.key,
  required final WorkspaceState state,
  required final SessionState? sessions,
  required final String area,
  required final BridgeSource source,
  required final List<RowAction> moves,
  required final _RowDrag drag,
  required final ValueChanged<_RowDrag> onDropped,
  required final String? place,
  required final int depth,
  required final bool expanded,
  required final VoidCallback onToggle,
}) extends StatefulWidget {
  @override
  State<_RepositorySourceRow> createState() => _RepositorySourceRowState();
}

class _RepositorySourceRowState() extends State<_RepositorySourceRow> {
  List<CheckoutHost>? _hosts;
  String? _readThrough;
  var _shown = false;
  var _loads = 0;
  late final Listenable? _recent = widget.sessions?.recent;
  Set<String?> _answering = const {};

  @override
  void initState() {
    super.initState();
    _recent?.addListener(_hostsChanged);
  }

  @override
  void dispose() {
    _recent?.removeListener(_hostsChanged);
    super.dispose();
  }

  void _hostsChanged() {
    if (_shown && !setEquals(_answering, _answeringNow)) unawaited(_load());
  }

  Set<String?> get _answeringNow => {
    for (final address in widget.sessions?.hostAddresses ?? const <String?>[])
      if (widget.sessions!.answers(address)) address,
  };

  @override
  void didUpdateWidget(_RepositorySourceRow old) {
    super.didUpdateWidget(old);
    if (old.source.repository != widget.source.repository) {
      _hosts = null;
      unawaited(_load());
    }
  }

  void _show(bool shown) {
    if (shown && !_shown) unawaited(_load());
    _shown = shown;
  }

  Future<void> _load() async {
    final sessions = widget.sessions;
    final repository = widget.source.repository;
    if (sessions == null || repository == null) return;
    final load = ++_loads;
    _answering = _answeringNow;
    try {
      final hosts = await checkoutHostsOf(sessions, githubKeyOf(repository));
      final readThrough = await widget.state.workspace.readThrough(
        sourceId: widget.source.id,
      );
      if (!mounted || load != _loads) return;
      setState(() {
        _hosts = hosts;
        _readThrough =
            readThrough ?? sessions.environmentOf(sessions.viewAddress);
      });
    } on Object catch (error) {
      if (mounted && load == _loads) {
        widget.state.report('The agent hosts could not be read: $error');
      }
    }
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
      ...widget.moves,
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
        .submenu('Read through', [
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
      _show(shown);
      return _SourceRow(
        name: widget.source.name,
        drag: widget.drag,
        onDropped: widget.onDropped,
        place: widget.place,
        icon: LucideIcons.folderGit,
        depth: widget.depth,
        folder: widget.place == null,
        expanded: widget.expanded,
        note: widget.state.repositoryLists.stuck(widget.source.id)
            ? 'Can’t refresh'
            : null,
        kind: 'GitHub repository',
        onOpen: widget.place == null
            ? widget.onToggle
            : () => widget.state.open.value = OpenPage.ofSource(
                widget.area,
                widget.source.id,
                widget.source.kind,
              ),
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
  for (final list in BridgeSourceList.values)
    _SourceRow(
      key: ValueKey('${source.id}/${list.name}'),
      name: sourceListName(list),
      icon: sourceListIcon(list),
      depth: depth,
      selected: opened?.source == source.id && opened?.list == list,
      onOpen: () => open(.repository(area, source.id, list)),
    ),
];
