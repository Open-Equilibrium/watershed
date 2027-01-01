import 'package:flutter/material.dart';

import '../menu.dart';
import '../owns.dart';

typedef Choice = (String label, bool chosen, VoidCallback onTap);

class const QueryAnchor({
  super.key,
  required final Widget Function(VoidCallback toggle, bool open) anchor,
  required final Widget Function(VoidCallback close) menu,
  final double? height = 360,
  final double? width,
  final bool above = false,
  final bool returnToButton = false,
  final bool end = false,
  final Object? group,
  final VoidCallback? onOpen,
  final bool Function({required bool outside})? mayClose,
}) extends StatefulWidget {
  @override
  State<QueryAnchor> createState() => QueryAnchorState();
}

class QueryAnchorState() extends State<QueryAnchor> with Owns {
  final _menu = OverlayPortalController();
  late final _anchor = own(FocusNode());
  FocusNode? _before;

  void open() {
    _before = widget.returnToButton ? null : FocusManager.instance.primaryFocus;
    setState(_menu.show);
    widget.onOpen?.call();
  }

  bool _mayClose({bool outside = false}) =>
      mounted &&
      _menu.isShowing &&
      (widget.mayClose?.call(outside: outside) ?? true);

  void _leave() {
    if (_mayClose(outside: true)) setState(_menu.hide);
  }

  void _close() {
    if (!_mayClose()) return;
    setState(_menu.hide);
    if (_anchor.hasFocus) return;
    final back = switch (_before) {
      null || FocusScopeNode() => null,
      final before => before.context == null ? null : before,
    };
    (back ?? _anchor.traversalDescendants.firstOrNull)?.requestFocus();
  }

  @override
  Widget build(BuildContext context) => AnchoredMenu(
    opener: true,
    controller: _menu,
    group: widget.group,
    height: widget.height,
    width: widget.width,
    above: widget.above,
    end: widget.end,
    onClose: _close,
    onLeave: _leave,
    menu: (_) => widget.menu(_close),
    child: EscapeCloses(
      menu: _menu,
      close: _close,
      focusNode: _anchor,
      child: widget.anchor(
        () => _menu.isShowing ? _close() : open(),
        _menu.isShowing,
      ),
    ),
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
