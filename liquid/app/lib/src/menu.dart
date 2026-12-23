import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'controls.dart';
import 'owned_subtree.dart';
import 'shortcuts/keymap.dart';
import 'theme/icons.dart';
import 'theme/theme.dart';
import 'theme/tokens.g.dart';

typedef MenuPin = ({String name, bool on, VoidCallback toggle});

sealed class MenuEntry {
  const MenuEntry();
}

final class MenuRow extends MenuEntry {
  const MenuRow({
    this.key,
    required String this.label,
    this.onTap,
    this.icon,
    this.leading,
    this.detail,
    this.description,
    this.trailing,
    this.checked = false,
    this.danger = false,
    this.disabledReason,
    this.wrap = false,
    this.pin,
  }) : child = null,
       submenuLabel = null,
       submenu = null;

  const MenuRow.submenu({
    this.key,
    required String this.label,
    required List<MenuEntry> this.submenu,
    this.submenuLabel,
    this.onTap,
    this.icon,
    this.detail,
    this.disabledReason,
  }) : leading = null,
       description = null,
       trailing = null,
       checked = false,
       danger = false,
       wrap = false,
       pin = null,
       child = null;

  const MenuRow.custom({
    this.key,
    required Widget this.child,
    this.onTap,
    this.leading,
    this.trailing,
    this.checked = false,
    this.disabledReason,
  }) : label = null,
       icon = null,
       detail = null,
       description = null,
       danger = false,
       wrap = false,
       pin = null,
       submenuLabel = null,
       submenu = null;

  final Key? key;
  final String? label;
  final Widget? child;
  final VoidCallback? onTap;
  final MenuPin? pin;
  final IconData? icon;
  final Widget? leading;
  final String? detail;
  final String? description;
  final Widget? trailing;
  final bool wrap;
  final bool checked;
  final bool danger;
  final String? disabledReason;

  final List<MenuEntry>? submenu;
  final String? submenuLabel;
}

final class MenuHeading extends MenuEntry {
  const MenuHeading(this.text);

  final String text;
}

final class MenuDivider extends MenuEntry {
  const MenuDivider();
}

final class MenuWidget extends MenuEntry {
  const MenuWidget(this.child);

  final Widget child;
}

class Menu extends StatefulWidget {
  const Menu({
    super.key,
    required this.entries,
    this.width,
    this.framed = true,
    this.keys,
    this.highlight,
    this.onHighlight,
    this.fromChecked = false,
    this.onLeave,
  });

  static const _headingHeight =
      WsMetrics.space3 + WsMetrics.lhSmallDense + WsMetrics.space1;
  static const _dividerHeight = 2 * _dividerGap + 1;
  static const _dividerGap = 5.0;

  static double heightOf(List<MenuEntry> entries) {
    var height = 2 * WsMetrics.space2;
    for (final entry in entries) {
      height += switch (entry) {
        MenuRow() => WsMetrics.rowMenu,
        MenuHeading() => _headingHeight,
        MenuDivider() => _dividerHeight,
        MenuWidget() => 0,
      };
    }
    return height;
  }

  final List<MenuEntry> entries;
  final double? width;
  final bool framed;
  final bool? keys;

  final int? highlight;
  final ValueChanged<int>? onHighlight;
  final bool fromChecked;
  final VoidCallback? onLeave;

  @override
  State<Menu> createState() => _MenuState();
}

final class _Shown {
  const _Shown(this.entry, this.top, {this.child = false});

  final MenuEntry entry;

  final int top;

  final bool child;
}

class _MenuState extends State<Menu> {
  late final _focus = FocusNode(debugLabel: 'Menu', onKeyEvent: _key);
  final _rows = <int, GlobalKey>{};
  final _opened = <int>{};
  int? _highlight;
  int? _pointed;

  List<_Shown> get _shown => [
    for (final (top, entry) in widget.entries.indexed) ...[
      _Shown(entry, top),
      if (entry is MenuRow && entry.submenu != null && _opened.contains(top))
        for (final child in entry.submenu!) _Shown(child, top, child: true),
    ],
  ];

  bool get _owned => widget.highlight == null;
  bool get _keyed => widget.keys ?? _owned;
  int? get _at => widget.highlight ?? _highlight;

  @override
  void initState() {
    super.initState();
    if (widget.fromChecked) {
      final at = widget.entries.indexWhere(
        (entry) => entry is MenuRow && entry.checked,
      );
      if (at >= 0) _highlight = at;
    }
    if (_keyed) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted) _focus.requestFocus();
      });
    }
  }

  @override
  void didUpdateWidget(Menu old) {
    super.didUpdateWidget(old);
    if (widget.highlight case final index? when index != old.highlight) {
      if (index != _pointed) {
        _reveal(index, down: index > (old.highlight ?? -1));
      }
    }
    _pointed = null;
    final last = _shown.length - 1;
    if (_highlight case final at? when at > last) {
      _highlight = last < 0 ? null : last;
    }
  }

  @override
  void dispose() {
    _focus.dispose();
    super.dispose();
  }

  bool _actionable(int index) {
    final entry = _shown[index].entry;
    return entry is MenuRow && (entry.onTap != null || entry.submenu != null);
  }

  int? _step(int by) {
    final count = _shown.length;
    var at = _at ?? (by > 0 ? -1 : count);
    for (var tries = 0; tries < count; tries++) {
      at = (at + by) % count;
      if (_actionable(at)) return at;
    }
    return _at;
  }

  int? _edge({required bool last}) {
    final count = _shown.length;
    for (var tries = 0; tries < count; tries++) {
      final index = last ? count - 1 - tries : tries;
      if (_actionable(index)) return index;
    }
    return null;
  }

  void _highlightAt(int index) {
    if (index == _at) return;
    if (_owned) setState(() => _highlight = index);
    widget.onHighlight?.call(index);
  }

  void _hover(int index) {
    if (index == _at) return;
    _pointed = index;
    _highlightAt(index);
  }

  void _reveal(int index, {required bool down}) =>
      WidgetsBinding.instance.addPostFrameCallback((_) {
        final context = _rows[index]?.currentContext;
        if (mounted && context != null) {
          Scrollable.ensureVisible(
            context,
            alignmentPolicy: down
                ? ScrollPositionAlignmentPolicy.keepVisibleAtEnd
                : ScrollPositionAlignmentPolicy.keepVisibleAtStart,
          );
        }
      });

  void _move(int? index) {
    if (index == null) return;
    final down = index > (_at ?? -1);
    _highlightAt(index);
    _reveal(index, down: down);
  }

  int? _flatOf(int top) =>
      _shown.indexWhere((shown) => !shown.child && shown.top == top);

  void _toggle(int top) {
    setState(() {
      if (!_opened.remove(top)) _opened.add(top);
    });
    if (_flatOf(top) case final at?) _highlightAt(at);
  }

  void _activate(int index) {
    final shown = _shown[index];
    final entry = shown.entry;
    if (entry is! MenuRow) return;
    if (entry.onTap case final onTap?) {
      onTap();
    } else if (entry.submenu != null) {
      _toggle(shown.top);
    }
  }

  void _expand() {
    final at = _at;
    if (at == null) return;
    final shown = _shown[at];
    final entry = shown.entry;
    if (shown.child || entry is! MenuRow || entry.submenu == null) return;
    if (!_opened.contains(shown.top)) setState(() => _opened.add(shown.top));
    final first = _shown.indexWhere((row) => row.child && row.top == shown.top);
    if (first >= 0) _move(first);
  }

  void _collapse() {
    final at = _at;
    if (at == null) return widget.onLeave?.call();
    final shown = _shown[at];
    if (shown.child) {
      setState(() => _opened.remove(shown.top));
      _move(_flatOf(shown.top));
    } else if (_opened.contains(shown.top)) {
      setState(() => _opened.remove(shown.top));
    } else {
      widget.onLeave?.call();
    }
  }

  KeyEventResult _key(FocusNode _, KeyEvent event) {
    if (!_keyed || event is KeyUpEvent) return KeyEventResult.ignored;
    switch (event.logicalKey) {
      case LogicalKeyboardKey.arrowDown:
        _move(_step(1));
      case LogicalKeyboardKey.arrowUp:
        _move(_step(-1));
      case LogicalKeyboardKey.home:
        _move(_edge(last: false));
      case LogicalKeyboardKey.end:
        _move(_edge(last: true));
      case LogicalKeyboardKey.arrowRight:
        _expand();
      case LogicalKeyboardKey.arrowLeft:
        _collapse();
      case LogicalKeyboardKey.enter || LogicalKeyboardKey.numpadEnter:
        final at = _at;
        if (event is! KeyRepeatEvent && at != null && at < _shown.length) {
          _activate(at);
        }
      default:
        final at = _at;
        final entry = at == null || at >= _shown.length
            ? null
            : _shown[at].entry;
        if (entry is! MenuRow || entry.pin == null || event is! KeyDownEvent) {
          return KeyEventResult.ignored;
        }
        final keys = Keymap.of(context).bindings(Command.pinThread);
        if (!keys.any(
          (keys) => keys.activator.accepts(event, HardwareKeyboard.instance),
        )) {
          return KeyEventResult.ignored;
        }
        entry.pin!.toggle();
    }
    return KeyEventResult.handled;
  }

  Widget _pin(MenuPin pin) {
    final keys = Keymap.of(context).label(Command.pinThread);
    final action = '${pin.on ? 'Unpin' : 'Pin'} ${pin.name}';
    return Tooltip(
      message: keys.isEmpty ? action : '$action ($keys)',
      excludeFromSemantics: true,
      child: Semantics(
        container: true,
        button: true,
        label: action,
        onTap: pin.toggle,
        child: GestureDetector(
          behavior: HitTestBehavior.opaque,
          excludeFromSemantics: true,
          onTap: pin.toggle,
          child: SizedBox.square(
            dimension: 20,
            child: Icon(
              pin.on ? LucideIcons.pinOff : LucideIcons.pin,
              size: WsMetrics.iconSm,
              color: context.ws.textMuted,
            ),
          ),
        ),
      ),
    );
  }

  Widget _row(
    BuildContext context,
    int index,
    MenuRow row, {
    required bool child,
  }) {
    final ws = context.ws;
    final submenu = row.submenu;
    final top = _shown[index].top;
    final open = _opened.contains(top);
    final enabled = row.onTap != null || submenu != null;
    final highlighted = enabled && index == _at;
    final tint = row.danger ? ws.danger : null;
    final reason = row.disabledReason;
    final shown = MouseRegion(
      onEnter: (_) {
        if (_actionable(index)) _hover(index);
      },
      child: GestureDetector(
        behavior: HitTestBehavior.opaque,
        onTap: row.onTap ?? (submenu == null ? null : () => _toggle(top)),
        child: Opacity(
          opacity: enabled ? 1 : 0.45,
          child: Container(
            key: row.key,
            height: row.wrap ? null : WsMetrics.rowMenu,
            constraints: row.wrap
                ? const BoxConstraints(minHeight: WsMetrics.rowMenu)
                : null,
            padding: EdgeInsets.only(
              left: menuInset + (child ? WsMetrics.space5 : 0),
              right: menuInset,
              top: row.wrap ? WsMetrics.space2 : 0,
              bottom: row.wrap ? WsMetrics.space2 : 0,
            ),
            decoration: highlighted
                ? BoxDecoration(
                    color: ws.glassHighlight,
                    border: Border.all(color: ws.glassHighlightRim),
                    borderRadius: BorderRadius.circular(WsMetrics.radius),
                  )
                : null,
            child: Row(
              spacing: menuInset,
              children: [
                if (row.leading case final leading?)
                  leading
                else if (row.icon case final icon?)
                  Icon(
                    icon,
                    size: WsMetrics.iconMd,
                    color: tint ?? (highlighted ? ws.text : ws.textMuted),
                  ),
                Expanded(
                  child:
                      row.child ??
                      (row.wrap ? _wrapped(context, row) : null) ??
                      _labelled(ws, row, tint ?? ws.text),
                ),
                if (submenu != null)
                  _chevron(ws, row, open: open, toggle: () => _toggle(top))
                else
                  ?row.trailing,
                if (row.pin case final pin? when pin.on || highlighted)
                  _pin(pin),
                if (row.checked)
                  Icon(
                    LucideIcons.check,
                    size: WsMetrics.iconMd,
                    color: ws.accent,
                  ),
              ],
            ),
          ),
        ),
      ),
    );
    return reason == null || enabled
        ? shown
        : Tooltip(message: reason, child: shown);
  }

  Widget _chevron(
    WsPalette ws,
    MenuRow row, {
    required bool open,
    required VoidCallback toggle,
  }) {
    final icon = Icon(
      open ? LucideIcons.chevronDown : LucideIcons.chevronRight,
      size: WsMetrics.iconSm,
      color: ws.textFaint,
    );
    final label = row.submenuLabel;
    return row.onTap == null || label == null
        ? icon
        : ChromeButton(
            label: label,
            tooltip: label,
            onPressed: toggle,
            builder: (context, hovered, focused) => icon,
          );
  }

  Widget _labelled(WsPalette ws, MenuRow row, Color color) {
    final label = Text(
      row.label!,
      maxLines: 1,
      overflow: TextOverflow.ellipsis,
      style: uiStyle(color),
    );
    final detail = row.detail;
    if (detail == null) return label;
    return LayoutBuilder(
      builder: (context, room) => Row(
        spacing: WsMetrics.space2,
        children: [
          ConstrainedBox(
            constraints: BoxConstraints(maxWidth: room.maxWidth * _labelShare),
            child: label,
          ),
          Expanded(
            child: Text(
              detail,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: smallStyle(ws.textFaint),
            ),
          ),
        ],
      ),
    );
  }

  Widget _wrapped(BuildContext context, MenuRow row) {
    final ws = context.ws;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      mainAxisSize: MainAxisSize.min,
      children: [
        Text(
          row.label!,
          style: TextStyle(fontSize: WsMetrics.fsUi, color: ws.text),
        ),
        if (row.description case final description?)
          Text(
            description,
            style: TextStyle(
              fontSize: WsMetrics.fsSmall,
              height: WsMetrics.lhSmallDense / WsMetrics.fsSmall,
              color: ws.textMuted,
            ),
          ),
      ],
    );
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final list = Padding(
      padding: const EdgeInsets.all(WsMetrics.space2),
      child: LayoutBuilder(
        builder: (context, constraints) {
          final column = Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              for (final (index, shown) in _shown.indexed)
                KeyedSubtree(
                  key: _rows.putIfAbsent(index, GlobalKey.new),
                  child: switch (shown.entry) {
                    MenuRow row => _row(
                      context,
                      index,
                      row,
                      child: shown.child,
                    ),
                    MenuHeading(:final text) => Padding(
                      padding: const EdgeInsets.fromLTRB(
                        menuInset,
                        WsMetrics.space3,
                        menuInset,
                        WsMetrics.space1,
                      ),
                      child: Text(
                        text,
                        style: TextStyle(
                          fontSize: WsMetrics.fsSmall,
                          height: (WsMetrics.lhSmallDense) / WsMetrics.fsSmall,
                          fontWeight: WsMetrics.fwSemibold,
                          color: ws.textMuted,
                        ),
                      ),
                    ),
                    MenuWidget(:final child) => child,
                    MenuDivider() => Padding(
                      padding: const EdgeInsets.symmetric(
                        vertical: Menu._dividerGap,
                        horizontal: WsMetrics.space1,
                      ),
                      child: Divider(
                        height: 1,
                        thickness: 1,
                        color: ws.glassRim,
                      ),
                    ),
                  },
                ),
            ],
          );
          return constraints.hasBoundedHeight
              ? SingleChildScrollView(child: column)
              : column;
        },
      ),
    );
    return Focus(
      focusNode: _focus,
      child: widget.framed
          ? FloatingPanel(width: widget.width, child: list)
          : list,
    );
  }
}

Future<T?> showContextMenu<T>(
  BuildContext context,
  Offset at,
  List<MenuEntry> Function(ValueChanged<T> choose) entries, {
  double width = WsMetrics.widthMenu,
  Listenable? listenable,
}) {
  final chosen = Navigator.of(context).push<T>(
    _MenuRoute<T>(
      at: at,
      width: width,
      entries: entries,
      listenable: listenable,
    ),
  );
  ownTopRoute(context);
  return chosen;
}

class _MenuRoute<T> extends PopupRoute<T> {
  _MenuRoute({
    required this.at,
    required this.width,
    required this.entries,
    required this.listenable,
  });

  final Offset at;
  final double width;
  final List<MenuEntry> Function(ValueChanged<T> choose) entries;
  final Listenable? listenable;

  @override
  Color? get barrierColor => null;

  @override
  bool get barrierDismissible => true;

  @override
  String? get barrierLabel => null;

  @override
  Duration get transitionDuration => Duration.zero;

  @override
  Widget buildPage(
    BuildContext context,
    Animation<double> animation,
    Animation<double> secondaryAnimation,
  ) => Material(
    type: MaterialType.transparency,
    child: CustomSingleChildLayout(
      delegate: _MenuPlacement(at),
      child: CallbackShortcuts(
        bindings: {
          const Keys(LogicalKeyboardKey.escape).activator: () =>
              Navigator.of(context).pop(),
        },
        child: ListenableBuilder(
          listenable: listenable ?? Listenable.merge(const []),
          builder: (context, _) => Menu(
            width: width,
            entries: entries((value) => Navigator.of(context).pop(value)),
          ),
        ),
      ),
    ),
  );
}

class _MenuPlacement extends SingleChildLayoutDelegate {
  _MenuPlacement(this.at, {this.margin = 0});

  final Offset at;
  final double margin;

  @override
  BoxConstraints getConstraintsForChild(BoxConstraints constraints) =>
      constraints.loosen().deflate(EdgeInsets.symmetric(vertical: margin));

  @override
  Offset getPositionForChild(Size size, Size childSize) => Offset(
    math.max(0, math.min(at.dx, size.width - childSize.width)),
    math.max(margin, math.min(at.dy, size.height - childSize.height - margin)),
  );

  @override
  bool shouldRelayout(_MenuPlacement old) =>
      old.at != at || old.margin != margin;
}

class MenuButton<T> extends StatefulWidget {
  const MenuButton({
    super.key,
    required this.entries,
    this.onSelected,
    this.child,
    this.icon,
    this.trigger,
    this.tooltip,
    this.semanticsLabel,
    this.enabled = true,
    this.width = WsMetrics.widthMenu,
    this.end = false,
    this.listenable,
    this.controller,
    this.onOpen,
    this.onClose,
    this.group,
    this.above = false,
    this.beside = false,
    this.fromChecked = false,
  });

  final bool above;
  final bool beside;
  final bool fromChecked;
  final Widget? child;
  final IconData? icon;
  final Object? group;
  final Widget Function(VoidCallback? open)? trigger;
  final List<MenuEntry> Function(ValueChanged<T> choose) entries;
  final ValueChanged<T>? onSelected;
  final String? tooltip;
  final String? semanticsLabel;
  final bool enabled;
  final double width;
  final bool end;
  final Listenable? listenable;
  final OverlayPortalController? controller;
  final VoidCallback? onOpen;
  final VoidCallback? onClose;

  @override
  State<MenuButton<T>> createState() => MenuButtonState<T>();
}

class MenuButtonState<T> extends State<MenuButton<T>> {
  final _own = OverlayPortalController();
  final _trigger = FocusNode(debugLabel: 'Menu button');
  FocusNode? _returnTo;

  OverlayPortalController get _menu => widget.controller ?? _own;

  @override
  void dispose() {
    _trigger.dispose();
    super.dispose();
  }

  void toggle() => _menu.isShowing ? hide() : show();

  void show() {
    _returnTo = widget.icon == null
        ? FocusManager.instance.primaryFocus
        : _trigger;
    _menu.show();
    widget.onOpen?.call();
  }

  void hide() {
    _menu.hide();
    final focus = _returnTo;
    if (focus != null && focus.context != null) focus.requestFocus();
    widget.onClose?.call();
  }

  void _choose(T value) {
    hide();
    if (mounted) widget.onSelected?.call(value);
  }

  @override
  Widget build(BuildContext context) {
    final onTap = widget.enabled ? toggle : null;
    final Widget trigger;
    if (widget.trigger case final build?) {
      trigger = build(onTap);
    } else if (widget.icon case final icon?) {
      trigger = LiquidIconButton(
        icon: icon,
        tooltip: widget.tooltip ?? '',
        semanticsLabel: widget.semanticsLabel,
        onPressed: onTap,
        focusNode: _trigger,
      );
    } else {
      final tap = GestureDetector(
        behavior: HitTestBehavior.opaque,
        onTap: onTap,
        child: widget.child,
      );
      trigger = switch (widget.tooltip) {
        final tooltip? => Tooltip(message: tooltip, child: tap),
        null => tap,
      };
    }
    return AnchoredMenu(
      controller: _menu,
      within: widget.group,
      above: widget.above,
      beside: widget.beside ? widget.width : null,
      end: widget.end,
      width: widget.width,
      height: Menu.heightOf(widget.entries(_choose)),
      onTapOutside: (_) => hide(),
      menu: (_) => CallbackShortcuts(
        bindings: {const Keys(LogicalKeyboardKey.escape).activator: hide},
        child: ListenableBuilder(
          listenable: widget.listenable ?? Listenable.merge(const []),
          builder: (context, _) => Menu(
            width: widget.width,
            entries: widget.entries(_choose),
            fromChecked: widget.fromChecked,
            onLeave: widget.beside ? hide : null,
          ),
        ),
      ),
      child: trigger,
    );
  }
}

({bool up, double above, double below}) menuRoom(
  Rect anchor,
  Size window,
  double? height, {
  double gap = WsMetrics.space1,
}) {
  final below = window.height - anchor.bottom - gap - WsMetrics.space1;
  final above = anchor.top - gap - WsMetrics.space1;
  return (
    up: height != null && height > below && above > below,
    above: above,
    below: below,
  );
}

class AnchoredMenu extends StatefulWidget {
  const AnchoredMenu({
    super.key,
    this.controller,
    required this.menu,
    required this.child,
    this.height,
    this.gap = WsMetrics.space1,
    this.onTapOutside,
    this.end = false,
    this.beside,
    this.width,
    this.minLeft = 0,
    this.group,
    this.within,
    this.above = false,
  });

  final Object? group;

  final Object? within;

  final bool above;

  final bool end;

  final double? beside;

  final double? width;

  final double minLeft;

  final OverlayPortalController? controller;

  final WidgetBuilder menu;

  final Widget child;

  final double? height;

  final double gap;

  final TapRegionCallback? onTapOutside;

  @override
  State<AnchoredMenu> createState() => _AnchoredMenuState();
}

class _AnchoredMenuState extends State<AnchoredMenu> {
  late final _menu = widget.controller ?? (OverlayPortalController()..show());

  @override
  Widget build(BuildContext context) {
    final AnchoredMenu(:height, :gap, :menu, :child) = widget;
    final tapped = widget.onTapOutside;
    return OverlayPortal.overlayChildLayoutBuilder(
      controller: _menu,
      overlayChildBuilder: (context, info) {
        final anchor = MatrixUtils.transformRect(
          info.childPaintTransform,
          Offset.zero & info.childSize,
        );
        final window = info.overlaySize;
        final up = menuRoom(anchor, window, height, gap: gap).up;
        Widget shown = Material(
          type: MaterialType.transparency,
          child: CallbackShortcuts(
            bindings: {
              const Keys(LogicalKeyboardKey.escape).activator: _menu.hide,
            },
            child: TextFieldTapRegion(child: menu(context)),
          ),
        );
        if (tapped != null) {
          shown = TapRegion(
            groupId: widget.group ?? _menu,
            onTapOutside: tapped,
            child: shown,
          );
        }
        if (widget.within case final within?) {
          shown = TapRegion(groupId: within, child: shown);
        }
        if (widget.beside case final width?) {
          final right = anchor.right + gap + width <= window.width;
          return Positioned.fill(
            child: CustomSingleChildLayout(
              delegate: _MenuPlacement(
                Offset(
                  right
                      ? anchor.right + gap
                      : math.max(widget.minLeft, anchor.left - gap - width),
                  anchor.top,
                ),
                margin: WsMetrics.space1,
              ),
              child: shown,
            ),
          );
        }
        final fit = widget.width == null ? null : window.width - widget.width!;
        final fromLeft = fit == null
            ? anchor.left
            : math.max(0.0, math.min(anchor.left, fit));
        final fromRight = fit == null
            ? window.width - anchor.right
            : math.max(0.0, math.min(window.width - anchor.right, fit));
        if (widget.above) {
          return Positioned(
            left: widget.end ? null : fromLeft,
            right: widget.end ? fromRight : null,
            bottom: window.height - anchor.top + gap,
            child: ConstrainedBox(
              constraints: BoxConstraints(
                maxHeight: math.max(0, anchor.top - gap - WsMetrics.space1),
              ),
              child: shown,
            ),
          );
        }
        return Positioned(
          left: widget.end ? null : fromLeft,
          right: widget.end ? fromRight : null,
          top: height == null
              ? anchor.bottom + gap
              : math.max(
                  WsMetrics.space1,
                  math.min(
                    up ? anchor.top - gap - height : anchor.bottom + gap,
                    window.height - WsMetrics.space1 - height,
                  ),
                ),
          child: ConstrainedBox(
            constraints: BoxConstraints(
              maxHeight: height == null
                  ? double.infinity
                  : math.max(0, window.height - 2 * WsMetrics.space1),
            ),
            child: shown,
          ),
        );
      },
      child: tapped == null
          ? child
          : TapRegion(groupId: widget.group ?? _menu, child: child),
    );
  }
}

const menuInset = 10.0;
const _labelShare = 0.6;

final class Picker {
  const Picker({
    required this.count,
    required this.chosen,
    required this.onChoose,
    required this.onTake,
    this.before = const {},
    this.width,
    this.field,
    this.onEscape,
  });

  final int count;
  final int chosen;
  final ValueChanged<int> onChoose;
  final ValueChanged<int> onTake;
  final Map<int, MenuEntry> before;
  final double? width;

  final TextEditingController? field;
  final VoidCallback? onEscape;

  int get _at => chosen.clamp(0, count == 0 ? 0 : count - 1);

  bool get _chorded =>
      HardwareKeyboard.instance.isShiftPressed ||
      HardwareKeyboard.instance.isControlPressed ||
      HardwareKeyboard.instance.isAltPressed ||
      HardwareKeyboard.instance.isMetaPressed;

  KeyEventResult key(KeyEvent event) {
    if (event is KeyUpEvent) return KeyEventResult.ignored;
    if (field case final text? when !text.value.composing.isCollapsed) {
      return KeyEventResult.ignored;
    }
    if (event.logicalKey == LogicalKeyboardKey.escape) {
      if (onEscape case final close?) {
        close();
        return KeyEventResult.handled;
      }
      return KeyEventResult.ignored;
    }
    if (count == 0) return KeyEventResult.ignored;
    final at = _at;
    switch (event.logicalKey) {
      case LogicalKeyboardKey.arrowDown when !_chorded:
        onChoose((at + 1) % count);
      case LogicalKeyboardKey.arrowUp when !_chorded:
        onChoose((at - 1 + count) % count);
      case LogicalKeyboardKey.home when !_chorded:
        onChoose(0);
      case LogicalKeyboardKey.end when !_chorded:
        onChoose(count - 1);
      case LogicalKeyboardKey.enter || LogicalKeyboardKey.numpadEnter:
        if (event is! KeyRepeatEvent) onTake(at);
      default:
        return KeyEventResult.ignored;
    }
    return KeyEventResult.handled;
  }

  Menu menu(
    MenuRow Function(int index, VoidCallback take) row, {
    bool framed = false,
    List<MenuEntry> top = const [],
  }) {
    final entries = [...top];
    final entryOf = <int, int>{};
    final itemAt = <int, int>{};
    for (var index = 0; index < count; index++) {
      if (before[index] case final above?) entries.add(above);
      entryOf[index] = entries.length;
      itemAt[entries.length] = index;
      entries.add(row(index, () => onTake(index)));
    }
    if (before[count] case final after?) entries.add(after);
    return Menu(
      width: width,
      framed: framed,
      highlight: entryOf[_at] ?? 0,
      onHighlight: (entry) {
        if (itemAt[entry] case final item?) onChoose(item);
      },
      entries: entries,
    );
  }
}

class ChoiceList extends StatefulWidget {
  const ChoiceList({
    super.key,
    required this.count,
    required this.itemBuilder,
    required this.onChoose,
    this.headings = const {},
    this.header,
    this.initial = 0,
    this.resetOn,
  });

  final int count;
  final Widget Function(BuildContext context, int index, bool chosen)
  itemBuilder;
  final ValueChanged<int> onChoose;

  final Map<int, String> headings;

  final Widget? header;

  final int initial;

  final Object? resetOn;

  @override
  State<ChoiceList> createState() => _ChoiceListState();
}

class _ChoiceListState extends State<ChoiceList> {
  late final _focus = FocusNode(
    debugLabel: 'Choices',
    onKeyEvent: (_, event) => _picker.key(event),
  );
  late int _chosen;

  @override
  void initState() {
    super.initState();
    _chosen = widget.initial;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted && widget.header == null) _focus.requestFocus();
    });
  }

  @override
  void didUpdateWidget(ChoiceList old) {
    super.didUpdateWidget(old);
    if (widget.count != old.count || widget.resetOn != old.resetOn) {
      _chosen = widget.initial;
    }
  }

  @override
  void dispose() {
    _focus.dispose();
    super.dispose();
  }

  Picker get _picker => Picker(
    count: widget.count,
    chosen: _chosen,
    onChoose: (index) => setState(() => _chosen = index),
    onTake: widget.onChoose,
    before: {
      for (final MapEntry(:key, :value) in widget.headings.entries)
        key: MenuHeading(value),
    },
  );

  @override
  Widget build(BuildContext context) => Focus(
    focusNode: _focus,
    child: Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        ?widget.header,
        _picker.menu(
          (index, take) => MenuRow.custom(
            child: widget.itemBuilder(context, index, index == _chosen),
            onTap: take,
          ),
        ),
      ],
    ),
  );
}

Widget choiceMenu(List<(String, bool, VoidCallback)> choices) => FloatingPanel(
  width: WsMetrics.widthMenu,
  child: ConstrainedBox(
    constraints: const BoxConstraints(maxHeight: 320),
    child: SingleChildScrollView(
      child: ChoiceList(
        count: choices.length,
        onChoose: (index) => choices[index].$3(),
        itemBuilder: (context, index, _) {
          final (label, checked, _) = choices[index];
          final ws = context.ws;
          return Row(
            spacing: WsMetrics.space2,
            children: [
              Expanded(
                child: Text(
                  label,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: TextStyle(fontSize: WsMetrics.fsUi, color: ws.text),
                ),
              ),
              if (checked)
                Icon(
                  LucideIcons.check,
                  size: WsMetrics.iconMd,
                  color: ws.accent,
                ),
            ],
          );
        },
      ),
    ),
  ),
);
