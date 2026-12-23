import 'package:flutter/material.dart';

import '../controls.dart';
import '../menu.dart';
import '../theme/icons.dart';
import '../theme/tokens.g.dart';
import 'block_handle.dart';

class const BlockBar({
  super.key,
  required final String name,
  required final OverlayPortalController more,
  required final bool hovered,
  final List<Widget> buttons = const [],
  required final List<MenuEntry> rows,
}) extends StatefulWidget {
  @override
  State<BlockBar> createState() => _BlockBarState();
}

class _BlockBarState() extends State<BlockBar> {
  void _changed() {
    if (mounted) setState(() {});
  }

  @override
  Widget build(BuildContext context) {
    final more = widget.more;
    if (!widget.hovered && !more.isShowing) return const SizedBox.shrink();
    final scope = BlockMenuScope.maybeOf(context);
    final rows = [
      if (scope != null) ...[
        arrangeRow(() {
          setState(more.hide);
          scope.arrange();
        }),
        const MenuDivider(),
      ],
      ...widget.rows,
    ];
    return FloatingPanel(
      padding: const .all(WsMetrics.space1),
      child: Row(
        mainAxisSize: .min,
        children: [
          ...widget.buttons,
          MenuButton<void>(
            controller: more,
            key: Key('${widget.name} more'),
            icon: LucideIcons.ellipsis,
            tooltip: 'More actions',
            width: 170,
            entries: (_) => rows,
            onOpen: _changed,
            onClose: _changed,
          ),
        ],
      ),
    );
  }
}
