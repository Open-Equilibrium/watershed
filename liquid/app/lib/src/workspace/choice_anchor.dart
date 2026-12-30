import 'package:flutter/material.dart';

import '../menu.dart';

typedef Choice = (String label, bool chosen, VoidCallback onTap);

class const QueryAnchor({
  super.key,
  required final Widget Function(VoidCallback toggle, bool open) anchor,
  required final Widget Function(VoidCallback close) menu,
  final double? height = 360,
  final Object? group,
}) extends StatefulWidget {
  @override
  State<QueryAnchor> createState() => _QueryAnchorState();
}

class _QueryAnchorState() extends State<QueryAnchor> {
  final _menu = OverlayPortalController();

  void _close() {
    if (mounted && _menu.isShowing) setState(_menu.hide);
  }

  @override
  Widget build(BuildContext context) => AnchoredMenu(
    opener: true,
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
  List<String> means = const [],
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
    ], means: means);
