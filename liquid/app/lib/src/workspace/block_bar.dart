import 'package:flutter/material.dart';

import '../controls.dart';
import '../theme/icons.dart';
import '../theme/tokens.g.dart';
import 'anchored_menu.dart';
import 'block_handle.dart';

class BlockBar extends StatefulWidget {
  const BlockBar({
    super.key,
    required this.name,
    required this.more,
    required this.hovered,
    this.buttons = const [],
    required this.rows,
  });

  final String name;

  final OverlayPortalController more;

  final bool hovered;

  final List<Widget> buttons;

  final List<MenuEntry> rows;

  @override
  State<BlockBar> createState() => _BlockBarState();
}

class _BlockBarState extends State<BlockBar> {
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
      padding: const EdgeInsets.all(WsMetrics.space1),
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          ...widget.buttons,
          AnchoredMenu(
            controller: more,
            onTapOutside: (_) => setState(more.hide),
            menu: (context) => Menu(width: 170, entries: rows),
            child: LiquidIconButton(
              key: Key('${widget.name} more'),
              icon: LucideIcons.ellipsis,
              tooltip: 'More actions',
              onPressed: () => setState(more.toggle),
            ),
          ),
        ],
      ),
    );
  }
}
