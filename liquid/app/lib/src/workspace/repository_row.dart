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

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final row = _RowShell(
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
          child: Text(
            name,
            maxLines: 1,
            overflow: TextOverflow.ellipsis,
            style: _rowText(context, selected: selected),
          ),
        ),
      ],
    );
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
