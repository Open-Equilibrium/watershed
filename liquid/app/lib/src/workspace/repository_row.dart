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

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final kind = this.kind;
    Widget row = _RowShell(
      selected: selected,
      onOpen: onOpen,
      depth: depth,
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
          ExcludeSemantics(
            excluding: kind != null,
            child: Text(
              note,
              maxLines: 1,
              style: TextStyle(
                color: ws.warning,
                fontSize: WsMetrics.fsCompact,
              ),
            ),
          ),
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

/// The three lists a repository Source unfolds into.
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
