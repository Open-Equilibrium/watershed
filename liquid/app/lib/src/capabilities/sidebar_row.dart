import 'package:flutter/material.dart';

import '../agent/side_row.dart';
import '../controls.dart';
import '../menu.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/agent_review.dart' show ReviewCount;
import 'area_meta.dart' show changesToReview;
import 'entry_menus.dart';
import 'sidebar_rows.dart';

const _step = 18.0;
const _count = 18 + WsMetrics.space2;

class CapabilitySideRow extends StatefulWidget {
  const CapabilitySideRow({
    super.key,
    required this.row,
    required this.node,
    required this.selected,
    required this.onOpen,
    required this.onKey,
    this.onToggle,
    this.mark,
    this.menu,
  });

  final CapabilityRow row;
  final FocusNode node;
  final bool selected;
  final VoidCallback onOpen;
  final VoidCallback? onToggle;
  final KeyEventResult Function(KeyEvent event) onKey;
  final String? mark;
  final EntryMenu? menu;

  @override
  State<CapabilitySideRow> createState() => _CapabilitySideRowState();
}

class _CapabilitySideRowState extends State<CapabilitySideRow> {
  var _hovered = false;
  var _focused = false;

  CapabilityRow get _row => widget.row;

  Future<void> _context(Offset at, EntryMenu menu) async {
    final run = await showContextMenu<VoidCallback>(context, at, menu);
    run?.call();
  }

  Widget _leading(WsPalette ws) {
    final toggle = widget.onToggle;
    if (toggle == null) {
      return switch (_row.icon) {
        final icon? => Icon(icon, size: WsMetrics.iconSm, color: ws.textFaint),
        null => const SizedBox.shrink(),
      };
    }
    final what = _row.folder ? 'folder' : 'files';
    return Tooltip(
      message: '${_row.open ? 'Hide' : 'Show'} ${_row.name} $what',
      child: Semantics(
        button: true,
        expanded: _row.open,
        label: '${_row.name} $what',
        onTap: toggle,
        child: GestureDetector(
          behavior: HitTestBehavior.opaque,
          onTap: toggle,
          child: Icon(
            _row.open ? LucideIcons.chevronDown : LucideIcons.chevronRight,
            size: WsMetrics.iconSm,
            color: ws.textMuted,
          ),
        ),
      ),
    );
  }

  Widget _note(WsPalette ws) => ExcludeSemantics(
    child: Text(
      widget.mark ?? _row.note!,
      maxLines: 1,
      overflow: TextOverflow.ellipsis,
      textAlign: TextAlign.end,
      style: widget.mark == null
          ? TextStyle(
              color: widget.selected ? ws.text : ws.textFaint,
              fontSize: WsMetrics.fsSmall,
            )
          : TextStyle(
              color: ws.warning,
              fontSize: WsMetrics.fsSmall,
              fontWeight: WsMetrics.fwSemibold,
            ),
    ),
  );

  Widget _more(EntryMenu menu, bool shown) => Opacity(
    opacity: shown ? 1 : 0,
    alwaysIncludeSemantics: true,
    child: Focus(
      canRequestFocus: false,
      onFocusChange: (focused) => setState(() => _focused = focused),
      child: MenuButton<VoidCallback>(
        icon: LucideIcons.ellipsis,
        tooltip: 'More actions',
        semanticsLabel: 'More actions for ${_row.name}',
        entries: menu,
        onSelected: (run) => run(),
      ),
    ),
  );

  Widget _name(WsPalette ws) => ExcludeSemantics(
    child: Text(
      _row.name,
      maxLines: 1,
      overflow: TextOverflow.ellipsis,
      style: TextStyle(
        color: _row.pale
            ? ws.textFaint
            : widget.selected
            ? ws.text
            : ws.textMuted,
        fontSize: WsMetrics.fsSide,
        height: WsMetrics.lhSide / WsMetrics.fsSide,
        fontWeight: widget.selected ? WsMetrics.fwSemibold : null,
      ),
    ),
  );

  Widget _content(WsPalette ws) {
    final menu = widget.menu;
    final shown = menu != null && (_hovered || _focused);
    final noted = widget.mark != null || _row.note != null;
    final changes = _row.changes;
    return Container(
      height: WsMetrics.rowSide,
      padding: EdgeInsetsDirectional.only(
        start: sideInset + _row.depth * _step,
        end: sideInset,
      ),
      child: Row(
        children: [
          SizedBox(
            width: _step,
            child: Center(child: _leading(ws)),
          ),
          const SizedBox(width: WsMetrics.space2),
          Expanded(
            child: LayoutBuilder(
              builder: (context, room) => Stack(
                alignment: AlignmentDirectional.centerEnd,
                children: [
                  Row(
                    children: [
                      ConstrainedBox(
                        constraints: BoxConstraints(
                          maxWidth:
                              room.maxWidth -
                              (shown
                                  ? WsMetrics.sizeButton
                                  : (noted ? WsMetrics.space2 : 0) +
                                        (changes > 0 ? _count : 0)),
                        ),
                        child: _name(ws),
                      ),
                      if (noted && !shown) ...[
                        const SizedBox(width: WsMetrics.space2),
                        Expanded(child: _note(ws)),
                      ] else if (changes > 0 && !shown)
                        const Spacer(),
                      if (changes > 0 && !shown) ...[
                        const SizedBox(width: WsMetrics.space2),
                        ReviewCount(
                          count: changes,
                          label: changesToReview(changes),
                        ),
                      ],
                    ],
                  ),
                  if (menu != null) _more(menu, shown),
                ],
              ),
            ),
          ),
        ],
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final content = _content(context.ws);
    final menu = widget.menu;
    final node = widget.node;
    return MouseRegion(
      onEnter: (_) => setState(() => _hovered = true),
      onExit: (_) => setState(() => _hovered = false),
      child: GestureDetector(
        onSecondaryTapUp: menu == null
            ? null
            : (details) => _context(details.globalPosition, menu),
        child: Semantics(
          label: _row.label,
          selected: widget.selected,
          child: Focus(
            focusNode: node,
            onKeyEvent: (_, event) => widget.onKey(event),
            child: InkWell(
              onTap: () {
                node.requestFocus();
                widget.onOpen();
              },
              canRequestFocus: false,
              customBorder: sideRowShape,
              child: ListenableBuilder(
                listenable: node,
                builder: (context, child) => FocusRing(
                  shown: node.hasPrimaryFocus,
                  shape: sideRowShape,
                  child: child!,
                ),
                child: widget.selected ? SoftStart(child: content) : content,
              ),
            ),
          ),
        ),
      ),
    );
  }
}
