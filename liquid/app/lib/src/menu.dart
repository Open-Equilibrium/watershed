import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart' show RenderSliver;
import 'package:flutter/services.dart';

import 'addressed_text.dart';
import 'after_build.dart';
import 'app_locale.dart';
import 'controls.dart';
import 'found_text.dart';
import 'kept_looks.dart';
import 'owned_subtree.dart';
import 'shortcuts/keymap.dart';
import 'theme/icons.dart';
import 'theme/theme.dart';
import 'theme/tokens.g.dart';
import 'told.dart';
import 'owns.dart';

typedef MenuPin = ({String name, bool on, VoidCallback toggle});

sealed class const MenuEntry();

final class MenuRow extends MenuEntry {
  const MenuRow({
    this.key,
    required this.label,
    this.lead,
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
       onMenu = null,
       submenuLabel = null,
       submenu = null;

  const MenuRow.submenu({
    this.key,
    required this.label,
    required List<MenuEntry> this.submenu,
    this.submenuLabel,
    this.onTap,
    this.icon,
    this.detail,
    this.disabledReason,
  }) : lead = null,
       leading = null,
       description = null,
       trailing = null,
       checked = false,
       danger = false,
       wrap = false,
       pin = null,
       onMenu = null,
       child = null;

  const MenuRow.custom({
    this.key,
    required Widget this.child,
    required this.label,
    this.onTap,
    this.leading,
    this.trailing,
    this.checked = false,
    this.disabledReason,
    this.onMenu,
    this.wrap = false,
  }) : lead = null,
       icon = null,
       detail = null,
       description = null,
       danger = false,
       pin = null,
       submenuLabel = null,
       submenu = null;

  final Key? key;
  final String label;
  final String? lead;
  final Widget? child;
  final VoidCallback? onTap;
  final ValueChanged<Offset>? onMenu;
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

final class const MenuHeading(final String text) extends MenuEntry;

final class const MenuDivider() extends MenuEntry;

final class const MenuWidget(final Widget child) extends MenuEntry;

class const Menu({
  super.key,
  required final List<MenuEntry> entries,
  final double? width,
  final bool framed = true,
  final bool? keys,
  final int? highlight,
  final ValueChanged<int>? onHighlight,
  final bool fromChecked = false,
  final VoidCallback? onLeave,
  final FocusNode? focus,
  final Object? resetOn,
  final bool tall = false,
}) extends StatefulWidget {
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

  @override
  State<Menu> createState() => _MenuState();
}

final class const _Shown(
  final MenuEntry entry,
  final int top, {
  final bool child = false,
});

final class const _Run(final GlobalKey key, final int first, final int end) {
  bool holds(int index) => index >= first && index < end;
}

class _MenuState() extends State<Menu> with Owns {
  late final _focus = widget.focus ?? own(FocusNode(debugLabel: 'Menu'));
  final _rows = <int, GlobalKey>{};
  final _runKeys = <int, GlobalKey>{};
  final _runs = <_Run>[];
  final _looks = KeptLooks<int>();
  late final _scroll = own(ScrollController());
  final _opened = <int>{};
  late var _shown = _laidOut();
  int? _highlight;
  int? _pointed;
  String _prefix = '';
  Duration? _lastLetter;

  List<_Shown> _laidOut() => [
    for (final (top, entry) in widget.entries.indexed) ...[
      _Shown(entry, top),
      if (entry is MenuRow && entry.submenu != null && _opened.contains(top))
        for (final child in entry.submenu!) _Shown(child, top, child: true),
    ],
  ];

  double get _rowHeight => widget.tall ? touchTarget : WsMetrics.rowMenu;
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
      _highlight = at < 0 ? _edge(last: false) : at;
    }
    if (_at case final at? when at >= 0) {
      if (at > 0) _reveal(at, down: true);
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted && _at == at) _tell(at);
      });
    }
    if (_keyed && widget.focus == null) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted) _focus.requestFocus();
      });
    }
  }

  @override
  void didUpdateWidget(Menu old) {
    super.didUpdateWidget(old);
    final previous = _spoken(old.highlight);
    _shown = _laidOut();
    final reset = widget.resetOn != old.resetOn;
    if (reset && _scroll.hasClients) _scroll.jumpTo(0);
    if (widget.highlight case final index?
        when index >= 0 &&
            (reset || index != old.highlight || previous != _spoken(index))) {
      if (reset || index != _pointed) {
        _reveal(index, down: index > (old.highlight ?? -1));
        _tell(index);
      }
    }
    _pointed = null;
    final last = _shown.length - 1;
    if (_highlight case final at? when at > last) {
      _highlight = last < 0 ? null : last;
    }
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
        if (!mounted) return;
        final run = _runs.where((run) => run.holds(index)).firstOrNull;
        if (run != null) return _bringIn(run, index);
        final context = _rows[index]?.currentContext;
        if (context != null) {
          Scrollable.ensureVisible(
            context,
            alignmentPolicy: down ? .keepVisibleAtEnd : .keepVisibleAtStart,
          );
        }
      });

  void _bringIn(_Run run, int index) {
    final sliver = run.key.currentContext?.findRenderObject();
    if (sliver is! RenderSliver || !_scroll.hasClients) return;
    final top =
        sliver.constraints.precedingScrollExtent +
        (index - run.first) * _rowHeight;
    final room = _scroll.position;
    final lowest = top + _rowHeight - room.viewportDimension;
    if (top < room.pixels) {
      _scroll.jumpTo(top);
    } else if (lowest > room.pixels) {
      _scroll.jumpTo(lowest);
    }
  }

  void _move(int? index) {
    if (index == null || index == _at) return;
    final down = index > (_at ?? -1);
    _highlightAt(index);
    _reveal(index, down: down);
    if (_owned) _tell(index);
  }

  String? _spoken(int? index) {
    if (index == null || index < 0) return null;
    return switch (_shown.elementAtOrNull(index)?.entry) {
      MenuRow(:final label, :final checked, :final disabledReason) => [
        label,
        if (checked) 'selected',
        ?disabledReason,
      ].join(', '),
      _ => null,
    };
  }

  void _tell(int index) {
    if (_spoken(index) case final text?) {
      announce(context, text);
    }
  }

  int? _flatOf(int top) =>
      _shown.indexWhere((shown) => !shown.child && shown.top == top);

  void _turn(int top, {required bool open}) => setState(() {
    open ? _opened.add(top) : _opened.remove(top);
    _shown = _laidOut();
  });

  void _toggle(int top) {
    _turn(top, open: !_opened.contains(top));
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
    if (!_opened.contains(shown.top)) _turn(shown.top, open: true);
    final first = _shown.indexWhere((row) => row.child && row.top == shown.top);
    if (first >= 0) _move(first);
  }

  void _collapse() {
    final at = _at;
    if (at == null) return widget.onLeave?.call();
    final shown = _shown[at];
    if (shown.child) {
      _turn(shown.top, open: false);
      _move(_flatOf(shown.top));
    } else if (_opened.contains(shown.top)) {
      _turn(shown.top, open: false);
    } else {
      widget.onLeave?.call();
    }
  }

  KeyEventResult _key(FocusNode _, KeyEvent event) {
    if (!_keyed || event is KeyUpEvent) return .ignored;
    final keys = HardwareKeyboard.instance;
    if (event.character case final letter?
        when _focus.hasPrimaryFocus &&
            event is KeyDownEvent &&
            !keys.isControlPressed &&
            !keys.isMetaPressed &&
            !keys.isAltPressed &&
            letter.trim().isNotEmpty &&
            letter.codeUnitAt(0) >= 32) {
      final last = _lastLetter;
      if (last == null || event.timeStamp - last > const Duration(seconds: 1)) {
        _prefix = '';
      }
      _lastLetter = event.timeStamp;
      _prefix += letter.toLowerCase();
      for (final (index, shown) in _shown.indexed) {
        if (shown.entry case MenuRow(:final label)
            when _actionable(index) &&
                label.toLowerCase().startsWith(_prefix)) {
          _move(index);
          return .handled;
        }
      }
    }
    switch (event.logicalKey) {
      case .arrowDown:
        _move(_step(1));
      case .arrowUp:
        _move(_step(-1));
      case .home:
        _move(_edge(last: false));
      case .end:
        _move(_edge(last: true));
      case .arrowRight:
        _expand();
      case .arrowLeft:
        _collapse();
      case .enter || .numpadEnter:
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
          return .ignored;
        }
        final keys = Keymap.of(context).bindings(.pinThread);
        if (!keys.any((keys) => keys.activator.accepts(event, .instance))) {
          return .ignored;
        }
        entry.pin!.toggle();
    }
    return .handled;
  }

  Widget _pin(BuildContext context, MenuPin pin) {
    final keys = Keymap.of(context).label(.pinThread);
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
          behavior: .opaque,
          excludeFromSemantics: true,
          onTap: pin.toggle,
          child: SizedBox.square(
            dimension: 20,
            child: SmallIcon(
              pin.on ? LucideIcons.pinOff : LucideIcons.pin,
              context.ws.textMuted,
            ),
          ),
        ),
      ),
    );
  }

  Widget _row(BuildContext context, int index, MenuRow row, _Shown at) {
    final ws = context.ws;
    final submenu = row.submenu;
    final _Shown(:top, :child) = at;
    final open = _opened.contains(top);
    final enabled = row.onTap != null || submenu != null;
    final highlighted = enabled && index == _at;
    final tint = row.danger ? ws.danger : null;
    final reason = row.disabledReason;
    final shown = MouseRegion(
      onHover: (event) {
        if (event.delta != Offset.zero && _actionable(index)) _hover(index);
      },
      child: MenuGesture(
        key: row.key ?? ValueKey((row.label, row.detail)),
        behavior: .opaque,
        excludeFromSemantics: !enabled,
        onTap: row.onTap ?? (submenu == null ? null : () => _toggle(top)),
        onSecondaryTapUp: switch (row.onMenu) {
          final open? => (details) => open(details.globalPosition),
          null => null,
        },
        child: Opacity(
          opacity: enabled ? 1 : 0.45,
          child: Container(
            height: row.wrap ? null : _rowHeight,
            constraints: row.wrap
                ? BoxConstraints(minHeight: _rowHeight)
                : null,
            padding: .only(
              left: menuInset + (child ? WsMetrics.space5 : 0),
              right: menuInset,
              top: row.wrap ? WsMetrics.space2 : 0,
              bottom: row.wrap ? WsMetrics.space2 : 0,
            ),
            decoration: highlighted
                ? BoxDecoration(
                    color: ws.glassHighlight,
                    border: .all(color: ws.glassHighlightRim),
                    borderRadius: .circular(WsMetrics.radius),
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
                      MenuLabel(
                        row.label,
                        lead: row.lead,
                        detail: row.detail,
                        color: tint,
                      ),
                ),
                if (submenu != null)
                  _chevron(ws, row, open: open, toggle: () => _toggle(top))
                else
                  ?row.trailing,
                if (row.pin case final pin? when pin.on || highlighted)
                  _pin(context, pin),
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
    final refused = enabled ? null : reason;
    return Semantics(
      container: true,
      button: enabled || refused != null,
      enabled: enabled || refused != null ? enabled : null,
      selected: row.checked ? true : null,
      expanded: submenu == null ? null : open,
      label: refused == null ? null : refusedLabel(row.label, refused),
      child: refused == null
          ? shown
          : Tooltip(
              message: refused,
              excludeFromSemantics: true,
              child: ExcludeSemantics(child: shown),
            ),
    );
  }

  Widget _chevron(
    WsPalette ws,
    MenuRow row, {
    required bool open,
    required VoidCallback toggle,
  }) {
    final icon = SmallIcon(
      open ? LucideIcons.chevronDown : LucideIcons.chevronRight,
      ws.textFaint,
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

  Widget _wrapped(BuildContext context, MenuRow row) {
    final ws = context.ws;
    return Column(
      crossAxisAlignment: .start,
      mainAxisSize: .min,
      children: [
        Text(
          row.label,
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

  Widget _entry(int index) {
    final shown = _shown[index];
    return _looks(index, (
      switch (shown.entry) {
        MenuHeading(:final text) => text,
        final entry => entry,
      },
      shown.top,
      shown.child,
      index == _at,
      _opened.contains(shown.top),
    ), (context) => _drawn(context, index, shown));
  }

  Widget _drawn(BuildContext context, int index, _Shown shown) {
    final ws = context.ws;
    return switch (shown.entry) {
      final MenuRow row => _row(context, index, row, shown),
      MenuHeading(:final text) => Padding(
        padding: const .fromLTRB(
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
        padding: const .symmetric(
          vertical: Menu._dividerGap,
          horizontal: WsMetrics.space1,
        ),
        child: Divider(height: 1, thickness: 1, color: ws.glassRim),
      ),
    };
  }

  Widget _keyedEntry(int index) => KeyedSubtree(
    key: _rows.putIfAbsent(index, GlobalKey.new),
    child: _entry(index),
  );

  static bool _even(_Shown shown) => switch (shown.entry) {
    MenuRow(:final wrap) => !wrap,
    _ => false,
  };

  List<Widget> _slivers() {
    _runs.clear();
    final slivers = <Widget>[];
    var index = 0;
    var rows = 0;
    while (index < _shown.length) {
      final first = index;
      while (index < _shown.length && _even(_shown[index])) {
        index++;
      }
      if (index == first) {
        final entry = _keyedEntry(index);
        slivers.add(
          SliverToBoxAdapter(
            child: _shown[index].entry is MenuRow
                ? IndexedSemantics(index: rows++, child: entry)
                : entry,
          ),
        );
        index++;
        continue;
      }
      final run = _Run(
        _runKeys.putIfAbsent(_runs.length, GlobalKey.new),
        first,
        index,
      );
      _runs.add(run);
      slivers.add(
        SliverFixedExtentList(
          key: run.key,
          itemExtent: _rowHeight,
          delegate: SliverChildBuilderDelegate(
            (context, at) => _entry(first + at),
            childCount: index - first,
            semanticIndexOffset: rows,
          ),
        ),
      );
      rows += index - first;
    }
    return slivers;
  }

  @override
  Widget build(BuildContext context) {
    final list = Padding(
      padding: const .all(WsMetrics.space2),
      child: LayoutBuilder(
        builder: (context, constraints) {
          if (constraints.hasBoundedHeight) {
            return CustomScrollView(
              controller: _scroll,
              shrinkWrap: true,
              semanticChildCount: _shown
                  .where((shown) => shown.entry is MenuRow)
                  .length,
              slivers: _slivers(),
            );
          }
          _runs.clear();
          return Column(
            mainAxisSize: .min,
            crossAxisAlignment: .stretch,
            children: [
              for (var index = 0; index < _shown.length; index++)
                _keyedEntry(index),
            ],
          );
        },
      ),
    );
    return Focus(
      focusNode: _focus,
      onKeyEvent: _key,
      child: widget.framed
          ? FloatingPanel(width: widget.width, child: list)
          : list,
    );
  }
}

class const MenuLabel(
  final String label, {
  final TextRange? mark,
  super.key,
  final String? lead,
  final String? detail,
  final Color? color,
}) extends StatelessWidget {
  static const _share = 0.6;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final text = Text.rich(
      TextSpan(
        children: [
          if (lead case final lead?)
            TextSpan(text: '$lead  ', style: uiStyle(ws.textMuted)),
          if (mark case final range?)
            markedText(TextSpan(text: label), [range], 0, ws.warning)
          else
            TextSpan(text: label),
        ],
      ),
      maxLines: 1,
      overflow: .ellipsis,
      style: uiStyle(color ?? ws.text),
    );
    final detail = this.detail;
    if (detail == null) return text;
    return LayoutBuilder(
      builder: (context, room) => Row(
        spacing: WsMetrics.space2,
        children: [
          ConstrainedBox(
            constraints: BoxConstraints(maxWidth: room.maxWidth * _share),
            child: text,
          ),
          Expanded(child: OneLine(detail, smallStyle(ws.textFaint))),
        ],
      ),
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

class _MenuRoute<T>({
  required final Offset at,
  required final double width,
  required final List<MenuEntry> Function(ValueChanged<T> choose) entries,
  required final Listenable? listenable,
}) extends PopupRoute<T> {
  @override
  Color? get barrierColor => null;

  @override
  bool get barrierDismissible => true;

  @override
  String get barrierLabel => closeArea;

  @override
  Duration get transitionDuration => .zero;

  @override
  Widget buildPage(
    BuildContext context,
    Animation<double> animation,
    Animation<double> secondaryAnimation,
  ) => Material(
    type: .transparency,
    child: CustomSingleChildLayout(
      delegate: MenuPlacement(at),
      child: CallbackShortcuts(
        bindings: {
          const Keys(.escape).activator: () => Navigator.of(context).pop(),
        },
        child: ListenableBuilder(
          listenable: listenable ?? .merge(const []),
          builder: (context, _) => Menu(
            width: width,
            entries: entries((value) => Navigator.of(context).pop(value)),
          ),
        ),
      ),
    ),
  );
}

class MenuPlacement(final Offset at, {final double margin = 0})
    extends SingleChildLayoutDelegate {
  @override
  BoxConstraints getConstraintsForChild(BoxConstraints constraints) =>
      constraints.loosen().deflate(.symmetric(vertical: margin));

  @override
  Offset getPositionForChild(Size size, Size childSize) => Offset(
    math.max(0, math.min(at.dx, size.width - childSize.width)),
    math.max(margin, math.min(at.dy, size.height - childSize.height - margin)),
  );

  @override
  bool shouldRelayout(MenuPlacement old) =>
      old.at != at || old.margin != margin;
}

class const EscapeCloses({
  super.key,
  required final OverlayPortalController menu,
  required final VoidCallback close,
  required final Widget child,
  final FocusNode? focusNode,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Focus(
    focusNode: focusNode,
    canRequestFocus: false,
    skipTraversal: true,
    includeSemantics: false,
    onKeyEvent: (_, event) {
      if (!menu.isShowing ||
          event is! KeyDownEvent ||
          event.logicalKey != .escape) {
        return .ignored;
      }
      close();
      return .handled;
    },
    child: child,
  );
}

typedef MenuPanel = ({double height, Widget Function(VoidCallback hide) build});

List<MenuEntry> _noEntries(Object? _) => const [];

class const MenuButton<T>({
  super.key,
  final List<MenuEntry> Function(ValueChanged<T> choose) entries = _noEntries,
  final MenuPanel? panel,
  final ValueChanged<T>? onSelected,
  final Widget? child,
  final IconData? icon,
  final Widget Function(VoidCallback? open)? trigger,
  final String? tooltip,
  final String? semanticsLabel,
  final bool enabled = true,
  final String? disabledReason,
  final double width = WsMetrics.widthMenu,
  final bool end = false,
  final Listenable? listenable,
  final OverlayPortalController? controller,
  final VoidCallback? onOpen,
  final VoidCallback? onClose,
  final FocusNode? Function()? returnTo,
  final Object? group,
  final bool above = false,
  final bool beside = false,
  final bool fromChecked = false,
}) extends StatefulWidget {
  @override
  State<MenuButton<T>> createState() => MenuButtonState<T>();
}

class MenuButtonState<T>() extends State<MenuButton<T>> with Owns {
  final _own = OverlayPortalController();
  late final _trigger = own(FocusNode(debugLabel: 'Menu button'));
  FocusNode? _returnTo;

  OverlayPortalController get _menu => widget.controller ?? _own;

  @override
  void didUpdateWidget(MenuButton<T> oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (widget.enabled || !_menu.isShowing) return;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted && !widget.enabled && _menu.isShowing) hide();
    });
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
    final focus = widget.returnTo?.call() ?? _returnTo;
    if (focus?.context != null) focus!.requestFocus();
    _leave();
  }

  void _leave() {
    _menu.hide();
    widget.onClose?.call();
  }

  void _choose(T value) {
    hide();
    if (mounted) widget.onSelected?.call(value);
  }

  @override
  Widget build(BuildContext context) {
    final onTap = widget.enabled && widget.disabledReason == null
        ? toggle
        : null;
    final Widget trigger;
    if (widget.trigger case final build?) {
      trigger = build(onTap);
    } else if (widget.icon case final icon?) {
      trigger = LiquidIconButton(
        icon: icon,
        tooltip: widget.tooltip ?? '',
        semanticsLabel: widget.semanticsLabel,
        onPressed: onTap,
        disabledReason: widget.disabledReason,
        focusNode: _trigger,
      );
    } else {
      final tap = TapButton(onTap: onTap, child: widget.child);
      trigger = switch (widget.tooltip) {
        final tooltip? => Tooltip(message: tooltip, child: tap),
        null => tap,
      };
    }
    final panel = widget.panel;
    return EscapeCloses(
      menu: _menu,
      close: hide,
      child: AnchoredMenu(
        opener: true,
        controller: _menu,
        within: widget.group,
        above: widget.above,
        beside: widget.beside ? widget.width : null,
        end: widget.end,
        width: widget.width,
        height: panel?.height ?? Menu.heightOf(widget.entries(_choose)),
        onClose: hide,
        onLeave: _leave,
        menu: (_) => panel != null
            ? FloatingPanel(
                width: widget.width,
                constraints: BoxConstraints(maxHeight: panel.height),
                child: panel.build(hide),
              )
            : ListenableBuilder(
                listenable: widget.listenable ?? .merge(const []),
                builder: (context, _) => Menu(
                  width: widget.width,
                  entries: widget.entries(_choose),
                  fromChecked: widget.fromChecked,
                  onLeave: widget.beside ? hide : null,
                ),
              ),
        child: trigger,
      ),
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

Widget inTapGroups(BuildContext origin, Widget child) {
  origin.visitAncestorElements((element) {
    final region = element.widget;
    if (region is TapRegion &&
        region is! TextFieldTapRegion &&
        region.enabled &&
        region.groupId != null) {
      child = TapRegion(groupId: region.groupId, child: child);
    }
    return true;
  });
  return child;
}

Widget fieldToolbar(BuildContext context, EditableTextState editor) =>
    inTapGroups(
      editor.context,
      const TextField().contextMenuBuilder!(context, editor),
    );

Widget caretMenu(
  Rect place,
  Size window,
  double width,
  double height,
  Widget menu,
) {
  final room = menuRoom(place, window, height);
  return Positioned(
    left: place.left.clamp(0.0, math.max(0.0, window.width - width)),
    top: room.up ? null : place.bottom + 4,
    bottom: room.up ? window.height - place.top + 4 : null,
    child: TextFieldTapRegion(
      child: ConstrainedBox(
        constraints: BoxConstraints(
          maxWidth: window.width,
          maxHeight: math.max(0, room.up ? room.above : room.below),
        ),
        child: menu,
      ),
    ),
  );
}

class const AnchoredMenu({
  super.key,
  final OverlayPortalController? controller,
  required final WidgetBuilder menu,
  required final Widget child,
  final Rect? Function()? anchor,
  final double? height,
  final double gap = WsMetrics.space1,
  final VoidCallback? onClose,
  final VoidCallback? onLeave,
  final bool end = false,
  final double? beside,
  final double? width,
  final double? fitWidth,
  final Object? group,
  final Object? within,
  final bool above = false,
  final bool opener = false,
}) extends StatefulWidget {
  @override
  State<AnchoredMenu> createState() => _AnchoredMenuState();
}

class const _Opened({
  required final ValueChanged<bool> tell,
  required final Widget child,
}) extends StatefulWidget {
  @override
  State<_Opened> createState() => _OpenedState();
}

class _OpenedState() extends State<_Opened> {
  @override
  void initState() {
    super.initState();
    widget.tell(true);
  }

  @override
  void dispose() {
    widget.tell(false);
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => widget.child;
}

class _AnchoredMenuState() extends State<AnchoredMenu> {
  late final _menu = widget.controller ?? (OverlayPortalController()..show());
  var _open = false;

  void _tell(bool open) => afterBuild(() {
    if (open != _open) setState(() => _open = open);
  });

  @override
  Widget build(BuildContext context) {
    final AnchoredMenu(:height, :gap, :menu, :onClose) = widget;
    final child = widget.opener
        ? MenuOpen(open: _open, child: widget.child)
        : widget.child;
    return OverlayPortal.overlayChildLayoutBuilder(
      controller: _menu,
      overlayChildBuilder: (context, info) {
        final anchor =
            widget.anchor?.call() ??
            MatrixUtils.transformRect(
              info.childPaintTransform,
              Offset.zero & info.childSize,
            );
        final window = info.overlaySize;
        final up = menuRoom(anchor, window, height, gap: gap).up;
        Widget shown = Material(
          type: .transparency,
          child: CallbackShortcuts(
            bindings: {const Keys(.escape).activator: onClose ?? _menu.hide},
            child: TextFieldTapRegion(
              child: widget.opener
                  ? _Opened(tell: _tell, child: menu(context))
                  : menu(context),
            ),
          ),
        );
        if (onClose != null) {
          shown = TapRegion(
            groupId: widget.group ?? _menu,
            onTapOutside: (_) => (widget.onLeave ?? onClose)(),
            child: shown,
          );
        }
        if (widget.within case final within?) {
          shown = TapRegion(groupId: within, child: shown);
        }
        if (widget.fitWidth case final width?) {
          return caretMenu(
            anchor,
            window,
            width,
            height ?? window.height,
            shown,
          );
        }
        if (widget.beside case final width?) {
          final right = anchor.right + gap + width <= window.width;
          return Positioned.fill(
            child: CustomSingleChildLayout(
              delegate: MenuPlacement(
                Offset(
                  right
                      ? anchor.right + gap
                      : math.max(0.0, anchor.left - gap - width),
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
        if (height == null && !widget.end) {
          return Positioned.fill(
            child: CustomSingleChildLayout(
              delegate: MenuPlacement(
                Offset(fromLeft, anchor.bottom + gap),
                margin: WsMetrics.space1,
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
                  ? .infinity
                  : math.max(0, window.height - 2 * WsMetrics.space1),
            ),
            child: shown,
          ),
        );
      },
      child: onClose == null
          ? child
          : TapRegion(groupId: widget.group ?? _menu, child: child),
    );
  }
}

const menuInset = 10.0;
const touchTarget = 44.0;

bool narrowWindow(BuildContext context) =>
    MediaQuery.sizeOf(context).width < 480;

final class const Picker({
  required final int count,
  required final int? chosen,
  required final ValueChanged<int> onChoose,
  required final ValueChanged<int> onTake,
  final Map<int, MenuEntry> before = const {},
  final double? width,
  final TextEditingController? field,
  final VoidCallback? onEscape,
}) {
  int? get _at => chosen?.clamp(0, count == 0 ? 0 : count - 1);

  bool get _chorded =>
      HardwareKeyboard.instance.isShiftPressed ||
      HardwareKeyboard.instance.isControlPressed ||
      HardwareKeyboard.instance.isAltPressed ||
      HardwareKeyboard.instance.isMetaPressed;

  KeyEventResult key(KeyEvent event, {int? current}) {
    if (event is KeyUpEvent) return .ignored;
    if (field case final text? when !text.value.composing.isCollapsed) {
      return event.logicalKey == .escape ? .skipRemainingHandlers : .ignored;
    }
    if (event.logicalKey == .escape) {
      if (onEscape case final close?) {
        close();
        return .handled;
      }
      return .ignored;
    }
    if (count == 0) return .ignored;
    final at = current ?? _at;
    if (at != null && (at < 0 || at >= count)) return .ignored;
    switch (event.logicalKey) {
      case .arrowDown when !_chorded:
        onChoose(((at ?? -1) + 1) % count);
      case .arrowUp when !_chorded:
        onChoose(((at ?? 0) - 1 + count) % count);
      case .home when !_chorded && at != null:
        onChoose(0);
      case .end when !_chorded && at != null:
        onChoose(count - 1);
      case .enter || .numpadEnter when at != null:
        if (event is! KeyRepeatEvent) onTake(at);
      default:
        return .ignored;
    }
    return .handled;
  }

  Menu menu(
    MenuRow Function(int index, VoidCallback take) row, {
    bool framed = false,
    List<MenuEntry> top = const [],
    Object? resetOn,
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
      highlight: _at == null ? -1 : entryOf[_at] ?? 0,
      onHighlight: (entry) {
        if (itemAt[entry] case final item?) onChoose(item);
      },
      entries: entries,
      resetOn: resetOn ?? field?.text,
    );
  }
}

Widget choiceMenu(
  List<(String, bool, VoidCallback)> choices, {
  List<String> means = const [],
}) => ConstrainedBox(
  constraints: const BoxConstraints(maxHeight: 320),
  child: Menu(
    width: WsMetrics.widthMenu,
    fromChecked: true,
    entries: [
      for (final (index, (label, checked, onTap)) in choices.indexed)
        MenuRow.custom(
          label: label,
          checked: checked,
          onTap: onTap,
          wrap: means.isNotEmpty,
          child: _choice(label, means.elementAtOrNull(index)),
        ),
    ],
  ),
);

Widget _choice(String label, String? meaning) => Column(
  crossAxisAlignment: .start,
  mainAxisSize: .min,
  children: [
    AddressedText(
      label,
      maxLines: 1,
      overflow: .ellipsis,
      style: const TextStyle(fontSize: WsMetrics.fsUi),
    ),
    if (meaning != null && meaning.isNotEmpty)
      Builder(
        builder: (context) =>
            Text(meaning, style: smallStyle(context.ws.textMuted)),
      ),
  ],
);
