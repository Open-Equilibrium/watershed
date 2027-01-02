import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';

import '../after_build.dart';
import '../controls.dart';
import '../owns.dart';
import '../menu.dart';
import '../rust/api/workspace.dart';
import '../shortcuts/keymap.dart';
import '../spelling/spelling.dart' show Choices;
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'page_views.dart';
import 'turn_into.dart';
import 'workspace_state.dart' show mutation;

class const BlockMenuScope({
  super.key,
  required final VoidCallback arrange,
  required super.child,
}) extends InheritedWidget {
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

const _handleSize = WsMetrics.lhProse;
const _handleGap = 6.0;
const _firstLineWithin = 48.0;

enum _Edge() {
  above,
  below,
}

class const FlowSlot({
  super.key,
  required final PageViews views,
  required final BridgeView view,
  required final int index,
  required final Widget child,
}) extends StatefulWidget {
  @override
  State<FlowSlot> createState() => _FlowSlotState();
}

class _FlowSlotState() extends State<FlowSlot> with Owns {
  final _handle = OverlayPortalController();
  late final _focus = own(FocusNode(debugLabel: 'Block'));
  var _line = _handleSize / 2;
  var _dragging = false;
  var _menu = false;
  _Edge? _drop;

  PageViews get _views => widget.views;
  BridgeView get _view => widget.view;
  bool get _selected => _views.selected.value == _view.id;

  @override
  void initState() {
    super.initState();
    listen(_views.selected, _selectionChanged);
    listen(_views.enterBlock, _enter);
    listen(_views.hovered, _sync);
    _focus.addListener(_focusChanged);
    if (_views.hovered.value == _view.id) _handle.show();
  }

  @override
  void didUpdateWidget(FlowSlot oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.views == widget.views) return;
    oldWidget.views
      ..enterBlock.removeListener(_enter)
      ..selected.removeListener(_selectionChanged)
      ..hovered.removeListener(_sync);
    widget.views
      ..enterBlock.addListener(_enter)
      ..selected.addListener(_selectionChanged)
      ..hovered.addListener(_sync);
  }

  void _enter() {
    if (_views.enterBlock.value != _view.id || _view.kind == .database) return;
    _views.enterBlock.value = null;
    _focus.requestFocus();
    PageViews.show(context);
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
    final shown =
        _views.hovered.value == _view.id || _dragging || _menu || _selected;
    if (shown) _measure();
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
        .write(mutation(.removeView, page: _views.page, view: _view.id), [
          _view.block,
        ])
        .then<void>((_) {}, onError: (Object _) {}),
  );

  void _delete() => _ranged
      ? _views.state.track(_views.deleteRange())
      : _own()
            .whereType<MenuRow>()
            .lastWhere(
              (row) => row.danger,
              orElse: () => const MenuRow(label: ''),
            )
            .onTap
            ?.call();

  bool get _ranged => _views.inRange(_view.id);

  Choices? _turn;

  Future<void> _readTurn() async {
    final caret = !_selected && _focus.hasFocus;
    const icon = LucideIcons.refreshCw;
    _turn = await turnInto(_views, _view.id, icon: icon, caret: caret);
  }

  Future<void> _open(VoidCallback open) async {
    await _readTurn();
    if (mounted && _handle.isShowing) open();
  }

  Future<void> _keyboardMenu() async {
    await _readTurn();
    if (!mounted) return;
    final box = context.findRenderObject()! as RenderBox;
    final action = await showContextMenu<VoidCallback>(
      context,
      box.localToGlobal(Offset(0, _line)),
      _menuEntries,
    );
    if (mounted) action?.call();
  }

  void _opened() {
    _set(() => _menu = true);
    _views.selected.value = _view.id;
  }

  void _closed() {
    _set(() => _menu = false);
    afterBuild(_focusChanged);
  }

  List<MenuEntry> _menuEntries(ValueChanged<VoidCallback> choose) => [
    ...?_turn?.call(choose),
    if (_ranged) ...[
      MenuRow(
        icon: LucideIcons.clipboardCopy,
        label: 'Copy',
        onTap: () => choose(() => _views.state.track(_views.copyRange())),
      ),
      const MenuDivider(),
      MenuRow(
        icon: LucideIcons.trash,
        label: 'Delete',
        danger: true,
        onTap: () => choose(_delete),
      ),
    ] else
      ..._ownEntries(choose),
  ];

  List<MenuEntry> _ownEntries(ValueChanged<VoidCallback> choose) => [
    arrangeRow(() => choose(() => _views.arrange(_view.id))),
    MenuRow(
      key: const Key('block history'),
      icon: LucideIcons.clock,
      label: 'Block history',
      onTap: () => choose(
        () => _views.state.history.value = (
          block: _view.block,
          name: _view.title.isEmpty ? _kindName(_view.kind) : _view.title,
          page: _views.page,
        ),
      ),
    ),
    const MenuDivider(),
    if (_view.kind != .database) ...[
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
    .section => 'Text',
    .database => 'Table',
    .code => 'Code',
    .media => 'Media',
    .whiteboard => 'Whiteboard',
    .calculation => 'Calculation',
    .chart => 'Chart',
    .math => 'Math',
    .app => 'App',
    .conversation => 'Conversation',
    .embed => 'Embed',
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
        label: entry.label,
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
        label: entry.label,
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
    final after = edge == .above
        ? (widget.index == 0 ? null : _views.at(widget.index - 1)?.id)
        : _view.id;
    unawaited(_views.moveBlock(dragged, after));
  }

  void _measure() {
    final line = _firstLine;
    if (line != _line) setState(() => _line = line);
  }

  double get _firstLine {
    final slot = context.findRenderObject()!;
    final text = _firstText(slot);
    if (text == null) return _handleSize / 2;
    const start = TextPosition(offset: 0);
    final center = switch (text) {
      RenderEditable() => text.getLocalRectForCaret(start).center,
      RenderParagraph() =>
        text.getOffsetForCaret(start, .zero) +
            Offset(0, text.getFullHeightForCaret(start) / 2),
      _ => Offset.zero,
    };
    final Offset(:dy) = MatrixUtils.transformPoint(
      text.getTransformTo(slot),
      center,
    );
    return dy > _firstLineWithin ? _handleSize / 2 : dy;
  }

  static RenderBox? _firstText(RenderObject at) {
    if (at case RenderParagraph() || RenderEditable()) return at as RenderBox;
    RenderBox? found;
    at.visitChildrenForSemantics((child) => found ??= _firstText(child));
    return found;
  }

  Widget _handleButton(Size size) {
    final ws = context.ws;
    return MouseRegion(
      opaque: false,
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
              border: .all(color: ws.accent),
              borderRadius: .circular(WsMetrics.radius),
            ),
          ),
        ),
        child: MenuButton<VoidCallback>(
          width: 220,
          entries: _menuEntries,
          onSelected: (action) => action(),
          onOpen: _opened,
          onClose: _closed,
          returnTo: () => _selected ? _focus : null,
          trigger: (open) => LiquidIconButton(
            key: Key('handle ${_view.id}'),
            icon: LucideIcons.gripVertical,
            canRequestFocus: false,
            size: _handleSize,
            tooltip: 'Drag to move, click to open the menu',
            on: _selected,
            onPressed: open == null ? null : () => unawaited(_open(open)),
          ),
        ),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    if (_views.enterBlock.value == _view.id) afterBuild(_enter);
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
        clipBehavior: .none,
        children: [
          Opacity(opacity: _dragging ? 0.4 : 1, child: widget.child),
          if (_drop == .above)
            Positioned(top: -3, left: 0, right: 0, child: line),
          if (_drop == .below)
            Positioned(bottom: -3, left: 0, right: 0, child: line),
        ],
      ),
    );
    final keys = Keymap.of(context);
    slot = CallbackShortcuts(
      bindings: {
        if (_selected || _view.kind == .code || _view.kind == .math) ...{
          const SingleActivator(.f10, shift: true): _keyboardMenu,
          const SingleActivator(.contextMenu): _keyboardMenu,
        },
        if (_selected) ...{
          ...keys.bind({
            .moveBlockUp: () => unawaited(_views.stepBlock(_view.id, -1)),
            .moveBlockDown: () => unawaited(_views.stepBlock(_view.id, 1)),
          }),
          const Keys(.arrowUp).repeating: () =>
              _views.adjacent(widget.index, -1),
          const Keys(.arrowDown).repeating: () =>
              _views.adjacent(widget.index, 1),
          ...Fixed.deleteBlock.bind([_delete, _delete]),
          const Keys(.escape).activator: () => _views.selected.value = null,
        },
      },
      child: Focus(
        focusNode: _focus,
        child: ValueListenableBuilder(
          valueListenable: _views.blockRange,
          builder: (context, _, child) {
            final ranged = _views.inRange(_view.id);
            return DecoratedBox(
              position: .foreground,
              decoration: _selected || ranged
                  ? BoxDecoration(
                      border: .all(color: ws.accent, width: 2),
                      borderRadius: .circular(WsMetrics.radius),
                    )
                  : const BoxDecoration(),
              child: ColoredBox(
                color: ranged ? ws.selected : Colors.transparent,
                child: child,
              ),
            );
          },
          child: slot,
        ),
      ),
    );
    return KeyedSubtree(
      key: Key('flow ${_view.id}'),
      child: BlockMenuScope(
        arrange: () => _views.arrange(_view.id),
        child: OverlayPortal.overlayChildLayoutBuilder(
          controller: _handle,
          overlayChildBuilder: (context, info) {
            final slot = this.context.findRenderObject()!;
            final viewport = RenderAbstractViewport.of(slot);
            final center = MatrixUtils.transformPoint(
              slot.getTransformTo(viewport),
              Offset(0, _line),
            );
            final visible = viewport.paintBounds
                .deflate(_handleSize / 2)
                .contains(center);
            afterBuild(_measure);
            final Offset(:dx, :dy) = MatrixUtils.transformPoint(
              info.childPaintTransform,
              Offset(0, _line),
            );
            return Positioned(
              left: dx - _handleSize - _handleGap,
              top: dy - _handleSize / 2,
              child: Listener(
                behavior: .translucent,
                onPointerDown: (event) {
                  if (_ranged) _views.rangePress = event.pointer;
                },
                child: Offstage(
                  offstage: !visible,
                  child: _handleButton(info.childSize),
                ),
              ),
            );
          },
          child: slot,
        ),
      ),
    );
  }
}

class const BlockPlaceholder({
  super.key,
  final String? kind,
  final IconData icon = LucideIcons.puzzle,
}) extends StatelessWidget {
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
      margin: const .symmetric(vertical: WsMetrics.space1),
      padding: const .symmetric(horizontal: WsMetrics.space4),
      decoration: BoxDecoration(
        color: ws.subtle,
        border: .all(color: ws.border),
        borderRadius: .circular(WsMetrics.radius),
      ),
      child: Row(
        children: [
          Icon(icon, size: 16, color: ws.textFaint),
          const SizedBox(width: 10),
          Flexible(child: OneLine(text, TextStyle(color: ws.textMuted))),
        ],
      ),
    );
  }
}
