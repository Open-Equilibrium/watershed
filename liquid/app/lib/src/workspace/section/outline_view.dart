import 'dart:async';

import 'package:flutter/material.dart';

import '../../after_build.dart';
import '../../controls.dart';
import '../../owns.dart';
import '../../menu.dart';
import '../../rust/api/workspace.dart';
import '../../theme/theme.dart';
import '../../theme/tokens.g.dart';
import 'page_outline.dart';

List<MenuEntry> outlineRows(
  BuildContext context,
  PageOutline outline,
  ValueChanged<BridgeHeading> take,
) => [
  for (final (i, h) in outline.headings.indexed)
    MenuRow.custom(
      label: 'Heading level ${h.level}, ${h.title}',
      key: Key('outline heading $i'),
      checked: i == outline.current,
      child: Padding(
        padding: .only(left: (h.level - 1) * 14.0),
        child: Semantics(
          label: 'Heading level ${h.level}, ${h.title}',
          excludeSemantics: true,
          child: OneLine(
            h.title,
            i == outline.current
                ? smallStyle(context.ws.text)
                      .copyWith(fontWeight: WsMetrics.fwSemibold)
                : smallStyle(context.ws.textMuted),
          ),
        ),
      ),
      onTap: () => take(h),
    ),
];

class const OutlineView({
  super.key,
  required final PageOutline outline,
  required final ScrollController scroll,
}) extends StatefulWidget {
  @override
  State<OutlineView> createState() => _OutlineViewState();
}

class _OutlineViewState() extends State<OutlineView> with Owns {
  static const _width = 248.0;

  final _menu = OverlayPortalController();
  bool _hover = false;
  bool _closing = false;

  PageOutline get _outline => widget.outline;

  @override
  void initState() {
    super.initState();
    listen(widget.scroll, _scroll);
    listen(_outline, _scroll);
  }

  @override
  void dispose() {
    _outline.wide = null;
    super.dispose();
  }

  void _scroll() {
    if (_outline.headings.isEmpty) return;
    afterBuild(() {
      final box = context.findRenderObject() as RenderBox?;
      if (box == null || !box.hasSize || !widget.scroll.hasClients) return;
      final point = box.localToGlobal(Offset(box.size.width / 2, 40));
      _outline.readAt(widget.scroll.offset, point);
    });
  }

  void _focused(bool inside) {
    if (inside && !_closing && !_menu.isShowing) unawaited(_outline.toggle());
    if (!inside && _menu.isShowing) setState(_menu.hide);
  }

  void _toggled() {
    setState(() => _hover = false);
    _closing = !_menu.isShowing;
    afterBuild(() => _closing = false);
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: _outline,
    builder: (context, _) => LayoutBuilder(
      builder: (context, bounds) {
        final wide = bounds.maxWidth >= readingWidth + 80;
        _outline.wide = wide;
        if (_outline.headings.isEmpty) return const SizedBox.shrink();
        return Align(
          alignment: .topRight,
          child: Padding(
            padding: const .only(right: 10, top: WsMetrics.space5),
            child: MouseRegion(
              onEnter: (_) => setState(() => _hover = true),
              onExit: (_) => setState(() => _hover = false),
              child: CallbackShortcuts(
                bindings: {const SingleActivator(.enter): _outline.toggle},
                child: Focus(
                  canRequestFocus: wide,
                  onFocusChange: _focused,
                  child: MenuButton<BridgeHeading>(
                    key: _outline.menu,
                    controller: _menu,
                    width: _width,
                    end: true,
                    fromChecked: true,
                    onOpen: _toggled,
                    onClose: _toggled,
                    onSelected: _outline.jump,
                    entries: (choose) => outlineRows(context, _outline, choose),
                    trigger: (_) => switch (_hover) {
                      _ when !wide || _menu.isShowing =>
                        const SizedBox.shrink(),
                      true => Menu(
                        width: _width,
                        keys: false,
                        entries: outlineRows(context, _outline, (heading) {
                          setState(() => _hover = false);
                          _outline.jump(heading);
                        }),
                      ),
                      false => _dashes(context.ws),
                    },
                  ),
                ),
              ),
            ),
          ),
        );
      },
    ),
  );

  Widget _dashes(WsPalette ws) {
    final headings = _outline.headings;
    final dashes = [
      for (final (i, h) in headings.indexed)
        if (headings.length <= 30 || h.level == 1) i,
    ];
    final active = dashes.lastWhere(
      (i) => i <= _outline.current,
      orElse: () => -1,
    );
    return Semantics(
      button: true,
      label: 'Outline, ${headings[_outline.current].title}',
      onTap: _outline.toggle,
      child: GestureDetector(
        onTap: _outline.toggle,
        behavior: .opaque,
        child: Padding(
          padding: const .all(WsMetrics.space2),
          child: FittedBox(
            fit: .scaleDown,
            child: Column(
              mainAxisSize: .min,
              crossAxisAlignment: .end,
              spacing: 9,
              children: [
                for (final i in dashes)
                  Container(
                    key: Key('outline dash $i'),
                    width: headings[i].level == 1 ? 16 : 10,
                    height: i == active ? 3 : 2,
                    color: i == active ? ws.text : ws.borderStrong,
                  ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}
