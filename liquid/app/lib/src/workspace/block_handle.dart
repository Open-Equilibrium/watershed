import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../controls.dart';
import '../menu.dart';
import '../rust/api/workspace.dart';
import '../shortcuts/keymap.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'page_views.dart';
import 'workspace_state.dart' show mutation;

class BlockMenuScope extends InheritedWidget {
  const BlockMenuScope({
    super.key,
    required this.arrange,
    required super.child,
  });

  final VoidCallback arrange;

  static BlockMenuScope? maybeOf(BuildContext context) =>
      context.dependOnInheritedWidgetOfExactType<BlockMenuScope>();

  @override
  bool updateShouldNotify(BlockMenuScope oldWidget) => false;
}

MenuRow arrangeRow(VoidCallback onTap) => MenuRow(
  key: const ValueKey('Arrange'),
  icon: LucideIcons.layoutGrid,
  label: 'Arrange',
  onTap: onTap,
);

enum _Edge { above, below }

class FlowSlot extends StatefulWidget {
  const FlowSlot({
    super.key,
    required this.views,
    required this.view,
    required this.index,
    required this.child,
  });

  final PageViews views;
  final BridgeView view;
  final int index;
  final Widget child;

  @override
  State<FlowSlot> createState() => _FlowSlotState();
}

class _FlowSlotState extends State<FlowSlot> {
  final _handle = OverlayPortalController();
  final _focus = FocusNode(debugLabel: 'Block');
  var _hovered = false;
  var _onHandle = false;
  var _dragging = false;
  var _menu = false;
  _Edge? _drop;

  PageViews get _views => widget.views;
  BridgeView get _view => widget.view;
  bool get _selected => _views.selected.value == _view.id;

  @override
  void initState() {
    super.initState();
    _views.selected.addListener(_selectionChanged);
    _focus.addListener(_focusChanged);
  }

  @override
  void didUpdateWidget(FlowSlot oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.views == widget.views) return;
    oldWidget.views.selected.removeListener(_selectionChanged);
    widget.views.selected.addListener(_selectionChanged);
  }

  @override
  void dispose() {
    _views.selected.removeListener(_selectionChanged);
    _focus.dispose();
    super.dispose();
  }

  void _selectionChanged() {
    if (!mounted) return;
    setState(() {});
    if (_selected && !_menu && !_focus.hasFocus) {
      _focus.requestFocus();
    }
    _sync();
  }

  void _focusChanged() {
    if (_focus.hasPrimaryFocus) {
      final keyboard =
          FocusManager.instance.highlightMode == FocusHighlightMode.traditional;
      if (keyboard && !_menu) _views.selected.value = _view.id;
    } else if (!_menu && _selected) {
      _views.selected.value = null;
    }
  }

  void _sync() {
    final shown = _hovered || _onHandle || _dragging || _menu || _selected;
    if (shown == _handle.isShowing) return;
    shown ? _handle.show() : _handle.hide();
  }

  void _set(VoidCallback change) {
    setState(change);
    _sync();
  }

  List<MenuEntry> _own() =>
      _views.blockRows[_view.id]?.call() ??
      [
        MenuRow(
          icon: LucideIcons.trash,
          label: 'Delete',
          danger: true,
          onTap: _remove,
        ),
      ];

  void _remove() => unawaited(
    _views
        .write(
          mutation(
            BridgeMutationKind.removeView,
            page: _views.page,
            view: _view.id,
          ),
          [_view.block],
        )
        .then<void>((_) {}, onError: (Object _) {}),
  );

  void _delete() => _own()
      .whereType<MenuRow>()
      .lastWhere((row) => row.danger, orElse: () => const MenuRow(label: ''))
      .onTap
      ?.call();

  void _opened() {
    _set(() => _menu = true);
    _views.selected.value = _view.id;
  }

  void _closed() {
    _set(() => _menu = false);
    if (_selected) _focus.requestFocus();
  }

  List<MenuEntry> _menuEntries(ValueChanged<VoidCallback> choose) => [
    arrangeRow(() => choose(() => _views.arrange(_view.id))),
    MenuRow(
      key: const Key('block history'),
      icon: LucideIcons.clock,
      label: 'Block history',
      onTap: () => choose(
        () => _views.state.history.value = (
          block: _view.block,
          name: _view.title.isEmpty ? _kindName(_view.kind) : _view.title,
          page: null,
        ),
      ),
    ),
    const MenuDivider(),
    if (_view.kind != BridgeBlockKind.database) ...[
      MenuRow(
        icon: LucideIcons.copy,
        label: 'Duplicate',
        onTap: () => choose(() => unawaited(_views.duplicateBlock(_view))),
      ),
      MenuRow(
        icon: LucideIcons.clipboardCopy,
        label: 'Copy',
        onTap: () => choose(() => unawaited(_views.copyBlock(_view))),
      ),
      const MenuDivider(),
    ],
    for (final entry in _own()) _choosing(entry, choose),
  ];

  static String _kindName(BridgeBlockKind kind) => switch (kind) {
    BridgeBlockKind.section => 'Text',
    BridgeBlockKind.database => 'Table',
    BridgeBlockKind.code => 'Code',
    BridgeBlockKind.media => 'Media',
    BridgeBlockKind.whiteboard => 'Whiteboard',
    BridgeBlockKind.calculation => 'Calculation',
    BridgeBlockKind.chart => 'Chart',
    BridgeBlockKind.math => 'Math',
    BridgeBlockKind.app => 'App',
    _ => 'Block',
  };

  static MenuEntry _choosing(
    MenuEntry entry,
    ValueChanged<VoidCallback> choose,
  ) {
    if (entry is! MenuRow || entry.onTap == null) return entry;
    final onTap = entry.onTap!;
    void chosen() => choose(onTap);
    return switch (entry.child) {
      final child? => MenuRow.custom(
        key: entry.key,
        leading: entry.leading,
        trailing: entry.trailing,
        checked: entry.checked,
        disabledReason: entry.disabledReason,
        onTap: chosen,
        child: child,
      ),
      null => MenuRow(
        key: entry.key,
        label: entry.label!,
        icon: entry.icon,
        leading: entry.leading,
        detail: entry.detail,
        trailing: entry.trailing,
        checked: entry.checked,
        danger: entry.danger,
        disabledReason: entry.disabledReason,
        onTap: chosen,
      ),
    };
  }

  _Edge? _edgeAt(Offset global, String dragged) {
    final box = context.findRenderObject() as RenderBox?;
    if (box == null || !box.hasSize) return null;
    final local = box.globalToLocal(global);
    final edge = local.dy < box.size.height / 2 ? _Edge.above : _Edge.below;
    final index = widget.index;
    final above = index == 0 ? null : _views.at(index - 1);
    if (edge == _Edge.above && index > 0 && above == null) return null;
    final after = edge == _Edge.above ? above?.id : _view.id;
    final from = _views.indexOf(dragged);
    if (from == null || after == dragged) return null;
    final before = from == 0 ? null : _views.at(from - 1);
    if (after == before?.id) return null;
    return edge;
  }

  void _dropped(String dragged, Offset global) {
    final edge = _edgeAt(global, dragged);
    _set(() => _drop = null);
    if (edge == null) return;
    final after = edge == _Edge.above
        ? (widget.index == 0 ? null : _views.at(widget.index - 1)?.id)
        : _view.id;
    unawaited(_views.moveBlock(dragged, after));
  }

  Widget _handleButton(Size size) {
    final ws = context.ws;
    return MouseRegion(
      hitTestBehavior: HitTestBehavior.translucent,
      onEnter: (_) => _set(() => _onHandle = true),
      onExit: (_) => _set(() => _onHandle = false),
      child: Align(
        alignment: Alignment.topLeft,
        child: Draggable<String>(
          data: _view.id,
          dragAnchorStrategy: pointerDragAnchorStrategy,
          onDragStarted: () {
            _views.selected.value = null;
            _set(() => _dragging = true);
          },
          onDragEnd: (_) {
            if (mounted) _set(() => _dragging = false);
          },
          feedback: Opacity(
            opacity: 0.5,
            child: Container(
              width: size.width,
              height: size.height.clamp(WsMetrics.rowMenu, 120),
              decoration: BoxDecoration(
                color: ws.accentSubtle,
                border: Border.all(color: ws.accent),
                borderRadius: BorderRadius.circular(WsMetrics.radius),
              ),
            ),
          ),
          child: MenuButton<VoidCallback>(
            width: 220,
            entries: _menuEntries,
            onSelected: (action) => action(),
            onOpen: _opened,
            onClose: _closed,
            trigger: (open) => LiquidIconButton(
              key: Key('handle ${_view.id}'),
              icon: LucideIcons.gripVertical,
              tooltip: 'Drag to move, click to open the menu',
              on: _selected,
              onPressed: open,
            ),
          ),
        ),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final line = Container(height: 2, color: ws.accent);
    Widget slot = DragTarget<String>(
      onWillAcceptWithDetails: (details) =>
          _edgeAt(details.offset, details.data) != null,
      onMove: (details) {
        final edge = _edgeAt(details.offset, details.data);
        if (edge != _drop) _set(() => _drop = edge);
      },
      onLeave: (_) => _set(() => _drop = null),
      onAcceptWithDetails: (details) => _dropped(details.data, details.offset),
      builder: (context, _, _) => Stack(
        clipBehavior: Clip.none,
        children: [
          Opacity(opacity: _dragging ? 0.4 : 1, child: widget.child),
          if (_drop == _Edge.above)
            Positioned(top: -3, left: 0, right: 0, child: line),
          if (_drop == _Edge.below)
            Positioned(bottom: -3, left: 0, right: 0, child: line),
        ],
      ),
    );
    final keys = Keymap.of(context);
    slot = CallbackShortcuts(
      bindings: _selected
          ? {
              ...keys.bind({
                Command.moveBlockUp: () =>
                    unawaited(_views.stepBlock(_view.id, -1)),
                Command.moveBlockDown: () =>
                    unawaited(_views.stepBlock(_view.id, 1)),
              }),
              ...Fixed.deleteBlock.bind([_delete, _delete]),
              const Keys(LogicalKeyboardKey.escape).activator: () =>
                  _views.selected.value = null,
            }
          : const {},
      child: Focus(
        focusNode: _focus,
        child: DecoratedBox(
          position: DecorationPosition.foreground,
          decoration: _selected
              ? BoxDecoration(
                  border: Border.all(color: ws.accent, width: 2),
                  borderRadius: BorderRadius.circular(WsMetrics.radius),
                )
              : const BoxDecoration(),
          child: slot,
        ),
      ),
    );
    return KeyedSubtree(
      key: Key('flow ${_view.id}'),
      child: BlockMenuScope(
        arrange: () => _views.arrange(_view.id),
        child: MouseRegion(
          onEnter: (_) => _set(() => _hovered = true),
          onExit: (_) => _set(() => _hovered = false),
          child: OverlayPortal.overlayChildLayoutBuilder(
            controller: _handle,
            overlayChildBuilder: (context, info) {
              final anchor = MatrixUtils.transformRect(
                info.childPaintTransform,
                Offset.zero & info.childSize,
              );
              return Positioned(
                left: anchor.left - WsMetrics.rowMenu,
                top: anchor.top,
                width: WsMetrics.rowMenu,
                height: math.max(anchor.height, WsMetrics.sizeButton),
                child: _handleButton(info.childSize),
              );
            },
            child: slot,
          ),
        ),
      ),
    );
  }
}

class BlockPlaceholder extends StatelessWidget {
  const BlockPlaceholder({
    super.key,
    this.kind,
    this.icon = LucideIcons.puzzle,
  });

  final String? kind;
  final IconData icon;

  String get text {
    final name = kind;
    return name == null || name.isEmpty
        ? 'This Block needs a newer version of Liquid.'
        : 'This “$name” Block needs a newer version of Liquid.';
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Container(
      height: 40,
      margin: const EdgeInsets.symmetric(vertical: WsMetrics.space1),
      padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space4),
      decoration: BoxDecoration(
        color: ws.subtle,
        border: Border.all(color: ws.border),
        borderRadius: BorderRadius.circular(WsMetrics.radius),
      ),
      child: Row(
        children: [
          Icon(icon, size: 16, color: ws.textFaint),
          const SizedBox(width: 10),
          Flexible(
            child: Text(
              text,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: TextStyle(color: ws.textMuted),
            ),
          ),
        ],
      ),
    );
  }
}
