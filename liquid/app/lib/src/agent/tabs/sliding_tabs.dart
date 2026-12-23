import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/semantics.dart';
import 'package:flutter/services.dart';

import '../../after_build.dart';
import '../../controls.dart';
import '../../theme/icons.dart';
import '../../theme/theme.dart';
import '../../theme/tokens.g.dart';
import '../browser_address_text.dart';

const _tabTop = WsMetrics.space2;
const _closeSize = 20.0;
const _tabShape = RoundedRectangleBorder(
  borderRadius: .all(.circular(WsMetrics.radius)),
);

typedef SlidingTab = ({
  String title,
  bool address,
  bool preview,
  String? status,
  ({bool muted, VoidCallback toggle})? sound,
  Widget Function(BuildContext context, bool selected) icon,
});

class const SlidingTabs<T extends Object>({
  super.key,
  required final List<T> all,
  required final T? selected,
  required final SlidingTab Function(T tab) look,
  required final ValueChanged<T> onSelect,
  required final ValueChanged<T> onClose,
  required final void Function(T tab, int to) onMove,
  required final void Function(T tab, Offset at) onMenu,
  required final Widget trailing,
  final bool shown = true,
  final bool joined = false,
  final bool closesAlone = true,
  final double height = WsMetrics.rowHeader,
  final double minWidth = WsMetrics.widthTabMin,
  final double maxWidth = WsMetrics.widthTab,
  final Set<T> picked = const {},
  final ValueChanged<T>? onKeep,
}) extends StatefulWidget {
  @override
  State<SlidingTabs<T>> createState() => _SlidingTabsState<T>();
}

class _SlidingTabsState<T extends Object>() extends State<SlidingTabs<T>> {
  final _scroll = ScrollController();
  final _nodes = <T, FocusNode>{};
  T? _dragged;
  T? _revealed;
  var _dragLeft = 0.0;
  var _width = WsMetrics.widthTab;
  var _count = 0;

  FocusNode _nodeOf(T tab) => _nodes[tab] ??= FocusNode(debugLabel: 'tab');

  @override
  void initState() {
    super.initState();
    afterBuild(_revealSelected);
  }

  @override
  void dispose() {
    _scroll.dispose();
    for (final node in _nodes.values) {
      node.dispose();
    }
    super.dispose();
  }

  @override
  void didUpdateWidget(SlidingTabs<T> old) {
    super.didUpdateWidget(old);
    final open = {...widget.all};
    final lost = _nodes.keys.where((tab) => !open.contains(tab)).toList();
    final selected = widget.selected;
    if (selected != null && lost.any((tab) => _nodes[tab]!.hasFocus)) {
      _nodeOf(selected).requestFocus();
    }
    if (lost.isEmpty && _revealed == selected && _count == open.length) return;
    afterBuild(() {
      for (final tab in lost) {
        if (!widget.all.contains(tab)) _nodes.remove(tab)?.dispose();
      }
      if (_revealed != widget.selected || _count != widget.all.length) {
        _revealSelected();
      }
    });
  }

  void _revealSelected() {
    final selected = widget.selected;
    _revealed = selected;
    _count = widget.all.length;
    if (selected == null) return;
    _reveal(widget.all.indexOf(selected) * _width, animate: true);
  }

  void _reveal(double left, {bool animate = false}) {
    if (!_scroll.hasClients) return;
    final position = _scroll.position;
    final to = position.pixels
        .clamp(
          math.max(0.0, left + _width - position.viewportDimension),
          math.max(0.0, left),
        )
        .clamp(0.0, position.maxScrollExtent)
        .toDouble();
    if (to == position.pixels) return;
    if (!animate || MediaQuery.disableAnimationsOf(context)) {
      return _scroll.jumpTo(to);
    }
    unawaited(
      _scroll.animateTo(
        to,
        duration: WsMetrics.motionFast,
        curve: Curves.easeOut,
      ),
    );
  }

  void _wheel(PointerSignalEvent event) {
    if (event is! PointerScrollEvent || !_scroll.hasClients) return;
    final by = event.scrollDelta;
    if (by.dy == 0 || by.dx != 0) return;
    final position = _scroll.position;
    GestureBinding.instance.pointerSignalResolver.register(
      event,
      (_) => _scroll.jumpTo(
        (position.pixels + by.dy).clamp(0.0, position.maxScrollExtent),
      ),
    );
  }

  bool _movesWith(T tab, T dragged) =>
      tab == dragged ||
      widget.picked.contains(dragged) && widget.picked.contains(tab);

  void _drag(T tab, double by) {
    final moving = widget.all.where((other) => _movesWith(other, tab)).toList();
    final before = moving.indexOf(tab);
    final last = widget.all.length - moving.length + before;
    setState(
      () => _dragLeft = (_dragLeft + by).clamp(before * _width, last * _width),
    );
    widget.onMove(tab, (_dragLeft / _width).round());
    _reveal(_dragLeft);
  }

  void _move(T tab, int by) {
    final to = widget.all.indexOf(tab) + by;
    if (to >= 0 && to < widget.all.length) widget.onMove(tab, to);
  }

  void _focusBeside(T tab, int by) {
    final all = widget.all;
    final next = all[(all.indexOf(tab) + by) % all.length];
    _nodeOf(next).requestFocus();
    _reveal(all.indexOf(next) * _width, animate: true);
  }

  Map<ShortcutActivator, VoidCallback> _keys(T tab) {
    const left = LogicalKeyboardKey.arrowLeft;
    const right = LogicalKeyboardKey.arrowRight;
    return {
      const SingleActivator(left): () => _focusBeside(tab, -1),
      const SingleActivator(right): () => _focusBeside(tab, 1),
      const SingleActivator(left, meta: true, shift: true): () =>
          _move(tab, -1),
      const SingleActivator(right, meta: true, shift: true): () =>
          _move(tab, 1),
      for (final key in [
        LogicalKeyboardKey.backspace,
        LogicalKeyboardKey.delete,
      ])
        SingleActivator(key): () => widget.onClose(tab),
    };
  }

  @override
  Widget build(BuildContext context) => LayoutBuilder(
    builder: (context, constraints) {
      const plus = WsMetrics.sizeButton + 2 * WsMetrics.space2;
      final room = constraints.maxWidth - plus;
      if (room <= 0) return const SizedBox.shrink();
      final all = widget.all;
      _width = (room / math.max(1, all.length)).clamp(
        widget.minWidth,
        widget.maxWidth,
      );
      return Row(
        children: [
          SizedBox(
            width: math.min(room, _width * all.length),
            child: Listener(
              onPointerSignal: _wheel,
              child: SingleChildScrollView(
                controller: _scroll,
                scrollDirection: .horizontal,
                child: _bar(all),
              ),
            ),
          ),
          Padding(
            padding: const .symmetric(horizontal: WsMetrics.space2),
            child: widget.trailing,
          ),
        ],
      );
    },
  );

  Widget _bar(List<T> all) {
    final dragged = _dragged;
    final still = MediaQuery.disableAnimationsOf(context);
    return Semantics(
      role: .tabBar,
      container: true,
      explicitChildNodes: true,
      child: FocusTraversalGroup(
        child: SizedBox(
          width: _width * all.length,
          height: widget.height,
          child: Stack(
            clipBehavior: .none,
            children: [
              for (final (index, tab) in all.indexed)
                if (dragged == null || !_movesWith(tab, dragged))
                  _placed(tab, index, all, still),
              if (dragged != null && all.contains(dragged))
                for (final (index, tab) in all.indexed)
                  if (_movesWith(tab, dragged)) _placed(tab, index, all, still),
            ],
          ),
        ),
      ),
    );
  }

  Widget _placed(T tab, int index, List<T> all, bool still) {
    final held = _dragged;
    final dragged = held != null && _movesWith(tab, held);
    return AnimatedPositionedDirectional(
      key: ValueKey(tab),
      duration: dragged || _dragged == null || still
          ? .zero
          : WsMetrics.motionFast,
      curve: Curves.easeOut,
      start: dragged
          ? _dragLeft + (index - all.indexOf(held)) * _width
          : index * _width,
      top: _tabTop,
      width: _width,
      height: widget.height - _tabTop,
      child: _Tab(
        look: widget.look(tab),
        joined: widget.joined,
        picked: widget.picked.contains(tab),
        index: index,
        keys: _keys(tab),
        node: _nodeOf(tab),
        selected: widget.shown && tab == widget.selected,
        reached: tab == (widget.selected ?? all.first),
        closes: widget.closesAlone || all.length > 1,
        onSelect: () => widget.onSelect(tab),
        onClose: () => widget.onClose(tab),
        onMenu: (at) => widget.onMenu(tab, at),
        onKeep: widget.look(tab).preview
            ? () => widget.onKeep?.call(tab)
            : null,
        onDragStart: () {
          if (!widget.picked.contains(tab)) widget.onSelect(tab);
          setState(() {
            _dragged = tab;
            _dragLeft = index * _width;
          });
        },
        onDrag: (by) => _drag(tab, by),
        onDragEnd: () => setState(() => _dragged = null),
      ),
    );
  }
}

class const _Tab({
  required final SlidingTab look,
  required final bool joined,
  required final bool picked,
  required final int index,
  required final Map<ShortcutActivator, VoidCallback> keys,
  required final FocusNode node,
  required final bool selected,
  required final bool reached,
  required final bool closes,
  required final VoidCallback onSelect,
  required final VoidCallback onClose,
  required final ValueChanged<Offset> onMenu,
  required final VoidCallback? onKeep,
  required final VoidCallback onDragStart,
  required final ValueChanged<double> onDrag,
  required final VoidCallback onDragEnd,
}) extends StatefulWidget {
  @override
  State<_Tab> createState() => _TabState();
}

class _TabState() extends State<_Tab> {
  var _hovered = false;
  var _focused = false;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final look = widget.look;
    final selected = widget.selected;
    final closes = _hovered || _focused || selected && widget.closes;
    widget.node.skipTraversal = !widget.reached;
    return Semantics(
      role: .tab,
      sortKey: OrdinalSortKey(widget.index.toDouble()),
      container: true,
      explicitChildNodes: true,
      selected: selected,
      label: [look.title, ?look.status].join(', '),
      onTap: widget.onSelect,
      child: Tooltip(
        message: look.title,
        waitDuration: WsMetrics.tooltipWait,
        excludeFromSemantics: true,
        child: CallbackShortcuts(
          bindings: widget.keys,
          child: FocusableActionDetector(
            focusNode: widget.node,
            includeFocusSemantics: false,
            mouseCursor: SystemMouseCursors.click,
            onShowHoverHighlight: (hovered) =>
                setState(() => _hovered = hovered),
            onShowFocusHighlight: (focused) =>
                setState(() => _focused = focused),
            actions: {
              ActivateIntent: CallbackAction<ActivateIntent>(
                onInvoke: (_) => widget.onSelect(),
              ),
            },
            child: GestureDetector(
              behavior: .opaque,
              excludeFromSemantics: true,
              supportedDevices: const {.mouse, .touch, .stylus},
              onTap: widget.onSelect,
              onDoubleTap: widget.onKeep,
              onTertiaryTapUp: (_) => widget.onClose(),
              onSecondaryTapUp: (details) =>
                  widget.onMenu(details.globalPosition),
              onHorizontalDragStart: (_) => widget.onDragStart(),
              onHorizontalDragUpdate: (details) => widget.onDrag(
                Directionality.of(context) == .rtl
                    ? -details.delta.dx
                    : details.delta.dx,
              ),
              onHorizontalDragEnd: (_) => widget.onDragEnd(),
              onHorizontalDragCancel: widget.onDragEnd,
              child: CustomPaint(
                painter: selected && widget.joined ? _JoinedTab(ws.card) : null,
                child: _body(ws, look, closes: closes),
              ),
            ),
          ),
        ),
      ),
    );
  }

  Widget _body(WsPalette ws, SlidingTab look, {required bool closes}) {
    final style = compactStyle(widget.selected ? ws.text : ws.textMuted)
        .copyWith(fontStyle: look.preview ? .italic : null);
    return Padding(
      padding: const .only(bottom: WsMetrics.space2),
      child: FocusRing(
        shown: _focused,
        shape: _tabShape,
        child: DecoratedBox(
          decoration: ShapeDecoration(
            shape: _tabShape,
            color: widget.picked || widget.selected && !widget.joined
                ? ws.selected
                : _hovered && !widget.selected
                ? ws.hover
                : null,
          ),
          child: Padding(
            padding: const EdgeInsetsDirectional.only(
              start: WsMetrics.space4,
              end: WsMetrics.space2,
            ),
            child: Stack(
              alignment: .centerEnd,
              children: [
                Row(
                  children: [
                    ExcludeSemantics(
                      child: SizedBox(
                        width: WsMetrics.iconMd,
                        child: Center(
                          child: look.icon(context, widget.selected),
                        ),
                      ),
                    ),
                    if (look.sound case final sound?)
                      _TabSound(title: look.title, sound: sound)
                    else
                      const SizedBox(width: WsMetrics.space3),
                    Expanded(
                      child: ExcludeSemantics(
                        child: look.address
                            ? BrowserAddressText(look.title, style: style)
                            : Text(
                                look.title,
                                maxLines: 1,
                                softWrap: false,
                                overflow: .ellipsis,
                                style: style,
                              ),
                      ),
                    ),
                    SizedBox(width: closes ? _closeSize : WsMetrics.space2),
                  ],
                ),
                _CloseTab(
                  title: look.title,
                  shown: closes,
                  onPressed: widget.onClose,
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}

class const _TabSound({
  required final String title,
  required final ({bool muted, VoidCallback toggle}) sound,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final (:muted, :toggle) = sound;
    return Tooltip(
      message: muted ? 'Unmute tab' : 'Mute tab',
      excludeFromSemantics: true,
      child: Semantics(
        container: true,
        button: true,
        label: muted ? 'Unmute $title' : 'Mute $title',
        onTap: toggle,
        child: GestureDetector(
          behavior: .opaque,
          excludeFromSemantics: true,
          onTap: toggle,
          child: SizedBox.square(
            dimension: _closeSize,
            child: Icon(
              muted ? LucideIcons.volumeOff : LucideIcons.volume2,
              size: WsMetrics.iconSm,
              color: context.ws.textFaint,
            ),
          ),
        ),
      ),
    );
  }
}

class const _CloseTab({
  required final String title,
  required final bool shown,
  required final VoidCallback onPressed,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    if (!shown) {
      return Semantics(
        container: true,
        button: true,
        label: 'Close $title',
        onTap: onPressed,
        child: const SizedBox.square(dimension: _closeSize),
      );
    }
    return ExcludeFocus(
      child: Semantics(
        container: true,
        child: ChromeButton(
          label: 'Close $title',
          onPressed: onPressed,
          builder: (context, hovered, _) => Container(
            width: _closeSize,
            height: _closeSize,
            alignment: .center,
            decoration: ShapeDecoration(
              shape: _tabShape,
              color: hovered ? ws.hoverCard : null,
            ),
            child: Icon(LucideIcons.x, size: 13, color: ws.textMuted),
          ),
        ),
      ),
    );
  }
}

class const _JoinedTab(final Color color) extends CustomPainter {
  @override
  void paint(Canvas canvas, Size size) {
    const round = WsMetrics.radius;
    final Size(:width, :height) = size;
    canvas.drawPath(
      Path()
        ..moveTo(-round, height)
        ..quadraticBezierTo(0, height, 0, height - round)
        ..lineTo(0, round)
        ..quadraticBezierTo(0, 0, round, 0)
        ..lineTo(width - round, 0)
        ..quadraticBezierTo(width, 0, width, round)
        ..lineTo(width, height - round)
        ..quadraticBezierTo(width, height, width + round, height)
        ..close(),
      Paint()..color = color,
    );
  }

  @override
  bool shouldRepaint(_JoinedTab old) => old.color != color;
}
