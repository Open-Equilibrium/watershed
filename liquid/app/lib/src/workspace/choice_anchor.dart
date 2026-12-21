import 'package:flutter/material.dart';

import '../menu.dart';

typedef Choice = (String label, bool chosen, VoidCallback onTap);

class QueryAnchor extends StatefulWidget {
  const QueryAnchor({
    super.key,
    required this.anchor,
    required this.menu,
    this.height = 360,
    this.group,
  });

  final Widget Function(VoidCallback toggle, bool open) anchor;
  final Widget Function(VoidCallback close) menu;
  final double? height;
  final Object? group;

  @override
  State<QueryAnchor> createState() => _QueryAnchorState();
}

class _QueryAnchorState extends State<QueryAnchor> {
  final _menu = OverlayPortalController();

  void _close() {
    if (mounted && _menu.isShowing) setState(_menu.hide);
  }

  @override
  Widget build(BuildContext context) => AnchoredMenu(
    controller: _menu,
    group: widget.group,
    height: widget.height,
    onTapOutside: (_) => _close(),
    menu: (_) => widget.menu(_close),
    child: widget.anchor(() => setState(_menu.toggle), _menu.isShowing),
  );
}

Widget Function(VoidCallback close) choosing(
  List<Choice> choices, {
  bool again = true,
}) =>
    (close) => choiceMenu([
      for (final (label, chosen, onTap) in choices)
        (
          label,
          chosen,
          () {
            close();
            if (again || !chosen) onTap();
          },
        ),
    ]);
