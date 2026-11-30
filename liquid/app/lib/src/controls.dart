import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'shortcuts/keymap.dart';
import 'shortcuts/shortcut_reveal.dart';
import 'theme/icons.dart';
import 'theme/theme.dart';
import 'theme/tokens.g.dart';

const double readingWidth = WsMetrics.widthReading;

class Hint extends StatelessWidget {
  const Hint(this.text, {super.key});

  final String text;

  @override
  Widget build(BuildContext context) {
    if (text.isEmpty || !ShortcutReveal.shown(context)) {
      return const SizedBox.shrink();
    }
    return SizedBox.shrink(
      child: OverflowBox(
        alignment: Alignment.centerLeft,
        maxWidth: double.infinity,
        maxHeight: double.infinity,
        child: KeyBadge(text),
      ),
    );
  }
}

class KeyBadge extends StatelessWidget {
  const KeyBadge(this.text, {super.key});

  final String text;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Container(
      padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space1),
      decoration: BoxDecoration(
        color: ws.text,
        borderRadius: BorderRadius.circular(WsMetrics.radiusSm),
        boxShadow: ws.shadow,
      ),
      child: Text(
        text,
        style: TextStyle(
          fontSize: WsMetrics.fsCaption,
          height: WsMetrics.lhCaption / WsMetrics.fsCaption,
          fontWeight: WsMetrics.fwSemibold,
          color: ws.surface,
        ),
      ),
    );
  }
}

class StatusBadge extends StatelessWidget {
  const StatusBadge({
    super.key,
    required this.text,
    required this.color,
    required this.background,
  });

  final String text;
  final Color color;
  final Color background;

  @override
  Widget build(BuildContext context) => Container(
    width: 22,
    height: 22,
    alignment: Alignment.center,
    decoration: BoxDecoration(
      color: background,
      borderRadius: BorderRadius.circular(WsMetrics.radiusSm),
    ),
    child: Text(
      text,
      style: TextStyle(
        color: color,
        fontWeight: WsMetrics.fwBold,
        fontSize: WsMetrics.fsSmall,
      ),
    ),
  );
}

class _Button extends StatelessWidget {
  const _Button({
    required this.label,
    required this.onPressed,
    required this.foreground,
    required this.background,
    this.outline,
    this.icon,
    this.shortcut,
    this.focusNode,
    this.semanticsLabel,
    this.disabledReason,
  }) : assert(
         onPressed != null || disabledReason != null,
         'A disabled button says why',
       );

  final String label;
  final String? shortcut;

  final String? semanticsLabel;

  final VoidCallback? onPressed;
  final Color foreground;
  final Color background;
  final Color? outline;

  final IconData? icon;

  final FocusNode? focusNode;

  final String? disabledReason;

  @override
  Widget build(BuildContext context) {
    final button = Semantics(
      button: true,
      enabled: onPressed != null,
      label: semanticsLabel,
      child: Material(
        color: background,
        shape: RoundedRectangleBorder(
          borderRadius: BorderRadius.circular(WsMetrics.radiusMd),
          side: outline == null ? BorderSide.none : BorderSide(color: outline!),
        ),
        child: InkWell(
          onTap: onPressed,
          focusNode: focusNode,
          canRequestFocus: focusNode != null,
          borderRadius: BorderRadius.circular(WsMetrics.radiusMd),
          child: Container(
            height: 28,
            padding: const EdgeInsets.symmetric(horizontal: _buttonPadding),
            child: Row(
              mainAxisSize: MainAxisSize.min,
              mainAxisAlignment: MainAxisAlignment.center,
              children: [
                if (icon case final icon?) ...[
                  Icon(icon, size: 16, color: foreground),
                  const SizedBox(width: WsMetrics.space2),
                ],
                Flexible(
                  child: ExcludeSemantics(
                    excluding: semanticsLabel != null,
                    child: Text(
                      label,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: _buttonLabel.copyWith(color: foreground),
                    ),
                  ),
                ),
              ],
            ),
          ),
        ),
      ),
    );
    if (onPressed == null) {
      return DisabledAction(reason: disabledReason!, child: button);
    }
    final hint = shortcut;
    if (hint == null || hint.isEmpty || !ShortcutReveal.shown(context)) {
      return button;
    }
    return BadgedAction(hint: hint, child: button);
  }
}

class BadgedAction extends StatelessWidget {
  const BadgedAction({super.key, required this.hint, required this.child});

  final String hint;

  final Widget child;

  @override
  Widget build(BuildContext context) => Stack(
    clipBehavior: Clip.none,
    fit: StackFit.passthrough,
    children: [
      child,
      Positioned(
        top: -9,
        right: -6,
        child: IgnorePointer(child: KeyBadge(hint)),
      ),
    ],
  );
}

class DisabledAction extends StatelessWidget {
  const DisabledAction({super.key, required this.reason, required this.child});

  final String reason;
  final Widget child;

  @override
  Widget build(BuildContext context) => Tooltip(
    message: reason,
    child: Opacity(opacity: 0.45, child: child),
  );
}

const _buttonLabel = TextStyle(
  fontWeight: WsMetrics.fwMedium,
  fontSize: WsMetrics.fsCompact,
);
const _buttonPadding = WsMetrics.space4;

class PrimaryButton extends StatelessWidget {
  const PrimaryButton({
    super.key,
    required this.label,
    required this.onPressed,
    this.shortcut,
    this.focusNode,
    this.disabledReason,
  });

  final String label;
  final String? shortcut;

  final VoidCallback? onPressed;
  final FocusNode? focusNode;
  final String? disabledReason;

  @override
  Widget build(BuildContext context) => _Button(
    label: label,
    shortcut: shortcut,
    onPressed: onPressed,
    focusNode: focusNode,
    disabledReason: disabledReason,
    foreground: context.ws.onAccent,
    background: context.ws.accent,
  );
}

class DangerButton extends StatelessWidget {
  const DangerButton({
    super.key,
    required this.label,
    required this.onPressed,
    this.shortcut,
    this.disabledReason,
  });

  final String label;
  final String? shortcut;

  final VoidCallback? onPressed;
  final String? disabledReason;

  @override
  Widget build(BuildContext context) => _Button(
    label: label,
    shortcut: shortcut,
    onPressed: onPressed,
    disabledReason: disabledReason,
    foreground: context.ws.onAccent,
    background: context.ws.danger,
  );
}

class DangerDialog extends StatelessWidget {
  const DangerDialog({
    super.key,
    required this.title,
    required this.children,
    this.action,
  });

  final String title;
  final List<Widget> children;
  final String? action;

  static TextStyle text(BuildContext context) => TextStyle(
    color: context.ws.textMuted,
    fontSize: WsMetrics.fsCompact,
    height: WsMetrics.lhCompact / WsMetrics.fsCompact,
  );

  @override
  Widget build(BuildContext context) => ActionDialog(
    title: title,
    cancelled: false,
    actions: [
      if (action case final label?)
        DangerButton(
          label: label,
          onPressed: () => Navigator.of(context).pop(true),
        ),
    ],
    children: children,
  );
}

class ActionDialog extends StatelessWidget {
  const ActionDialog({
    super.key,
    required this.title,
    required this.children,
    required this.actions,
    this.cancelled,
    this.dismiss,
    this.dismissible = true,
    this.dismissReason,
  });

  final String title;
  final List<Widget> children;
  final List<Widget> actions;
  final Object? cancelled;

  final String? dismiss;

  final bool dismissible;
  final String? dismissReason;

  VoidCallback? get _main => switch (actions.firstOrNull) {
    PrimaryButton(:final onPressed) ||
    DangerButton(:final onPressed) => onPressed,
    _ => null,
  };

  KeyEventResult _enter(KeyEvent event) {
    final main = _main;
    final field = FocusManager.instance.primaryFocus?.context
        ?.findAncestorWidgetOfExactType<EditableText>();
    if (main == null ||
        event is! KeyDownEvent ||
        event.logicalKey != LogicalKeyboardKey.enter ||
        (field != null && field.maxLines != 1)) {
      return KeyEventResult.ignored;
    }
    main();
    return KeyEventResult.handled;
  }

  @override
  Widget build(BuildContext context) => CallbackShortcuts(
    bindings: {
      if (dismissible)
        const Keys(LogicalKeyboardKey.escape).activator: () =>
            Navigator.of(context).pop(cancelled),
    },
    child: PopScope(
      canPop: dismissible,
      child: Focus(
        autofocus: true,
        onKeyEvent: (_, event) => _enter(event),
        child: Dialog(
          backgroundColor: context.ws.surface,
          shape: RoundedRectangleBorder(
            borderRadius: BorderRadius.circular(WsMetrics.radiusXl),
          ),
          child: ConstrainedBox(
            constraints: const BoxConstraints(maxWidth: 520),
            child: Padding(
              padding: const EdgeInsets.all(WsMetrics.space5),
              child: Column(
                mainAxisSize: MainAxisSize.min,
                crossAxisAlignment: CrossAxisAlignment.stretch,
                spacing: WsMetrics.space4,
                children: [
                  Text(
                    title,
                    style: Theme.of(context).textTheme.titleSmall
                        ?.copyWith(fontWeight: WsMetrics.fwSemibold),
                  ),
                  Flexible(
                    child: SingleChildScrollView(
                      child: Column(
                        mainAxisSize: MainAxisSize.min,
                        crossAxisAlignment: CrossAxisAlignment.stretch,
                        spacing: WsMetrics.space4,
                        children: children,
                      ),
                    ),
                  ),
                  OverflowBar(
                    alignment: MainAxisAlignment.end,
                    spacing: WsMetrics.space3,
                    overflowSpacing: WsMetrics.space3,
                    overflowDirection: VerticalDirection.up,
                    children: [
                      SecondaryButton(
                        label:
                            dismiss ?? (actions.isEmpty ? 'Close' : 'Cancel'),
                        shortcut: 'esc',
                        onPressed: dismissible
                            ? () => Navigator.of(context).pop(cancelled)
                            : null,
                        disabledReason: dismissReason,
                      ),
                      for (final action in actions.reversed)
                        ShortcutReveal.shown(context) &&
                                _main != null &&
                                identical(action, actions.first)
                            ? BadgedAction(hint: '⏎', child: action)
                            : action,
                    ],
                  ),
                ],
              ),
            ),
          ),
        ),
      ),
    ),
  );
}

class LargeDialog extends StatelessWidget {
  const LargeDialog({
    super.key,
    required this.onClose,
    this.alignment = Alignment.center,
    required this.child,
  });

  final VoidCallback onClose;

  final AlignmentGeometry alignment;

  final Widget child;

  @override
  Widget build(BuildContext context) => CallbackShortcuts(
    bindings: {const SingleActivator(LogicalKeyboardKey.escape): onClose},
    child: Stack(
      children: [
        Positioned.fill(
          child: GestureDetector(
            onTap: onClose,
            child: ColoredBox(color: context.ws.scrim),
          ),
        ),
        Align(alignment: alignment, child: child),
      ],
    ),
  );
}

class LoadingRow extends StatefulWidget {
  const LoadingRow({super.key});

  @override
  State<LoadingRow> createState() => _LoadingRowState();
}

class _LoadingRowState extends State<LoadingRow> {
  Timer? _delay;
  var _shown = false;

  @override
  void initState() {
    super.initState();
    _delay = Timer(WsMetrics.motionPanel, () => setState(() => _shown = true));
  }

  @override
  void dispose() {
    _delay?.cancel();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return SizedBox(
      height: WsMetrics.rowMenu,
      child: _shown
          ? Padding(
              padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space3),
              child: Row(
                spacing: WsMetrics.space3,
                children: [
                  SizedBox.square(
                    dimension: WsMetrics.iconSm,
                    child: CircularProgressIndicator(
                      strokeWidth: 1.5,
                      color: ws.textFaint,
                    ),
                  ),
                  Text(
                    'Loading…',
                    style: TextStyle(
                      fontSize: WsMetrics.fsSmall,
                      color: ws.textMuted,
                    ),
                  ),
                ],
              ),
            )
          : null,
    );
  }
}

class WarningNotice extends StatelessWidget {
  const WarningNotice(
    this.text, {
    super.key,
    this.danger = false,
    this.info = false,
  });

  final String text;

  final bool danger;

  final bool info;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Container(
      padding: const EdgeInsets.symmetric(
        horizontal: WsMetrics.space4,
        vertical: WsMetrics.space3,
      ),
      decoration: BoxDecoration(
        color: info
            ? ws.subtle
            : danger
            ? ws.dangerSubtle
            : ws.warningSubtle,
        borderRadius: BorderRadius.circular(WsMetrics.radiusMd),
      ),
      child: SelectableText(
        text,
        style: TextStyle(
          color: info
              ? ws.textMuted
              : danger
              ? ws.danger
              : ws.warning,
          fontSize: WsMetrics.fsCompact,
        ),
      ),
    );
  }
}

class SecondaryButton extends StatelessWidget {
  const SecondaryButton({
    super.key,
    required this.label,
    required this.onPressed,
    this.icon,
    this.shortcut,
    this.color,
    this.focusNode,
    this.semanticsLabel,
    this.disabledReason,
  });

  final String label;
  final IconData? icon;
  final String? shortcut;
  final Color? color;
  final VoidCallback? onPressed;
  final FocusNode? focusNode;
  final String? semanticsLabel;
  final String? disabledReason;

  @override
  Widget build(BuildContext context) => _Button(
    label: label,
    icon: icon,
    shortcut: shortcut,
    onPressed: onPressed,
    focusNode: focusNode,
    semanticsLabel: semanticsLabel,
    disabledReason: disabledReason,
    foreground: color ?? context.ws.text,
    background: context.ws.canvas,
    outline: context.ws.borderStrong,
  );
}

class GhostButton extends StatelessWidget {
  const GhostButton({
    super.key,
    required this.label,
    required this.onPressed,
    this.icon,
    this.shortcut,
    this.focusNode,
    this.on = false,
  });

  final String label;
  final IconData? icon;
  final String? shortcut;
  final VoidCallback onPressed;
  final FocusNode? focusNode;
  final bool on;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return _Button(
      label: label,
      icon: icon,
      shortcut: shortcut,
      onPressed: onPressed,
      focusNode: focusNode,
      foreground: on ? ws.accent : ws.textMuted,
      background: on ? ws.accentSubtle : Colors.transparent,
      outline: on ? ws.accent.withValues(alpha: 0.4) : null,
    );
  }
}

class FloatingPanel extends StatelessWidget {
  const FloatingPanel({
    super.key,
    this.width,
    this.constraints,
    this.padding,
    this.clipBehavior = Clip.none,
    required this.child,
  });

  final double? width;
  final BoxConstraints? constraints;
  final EdgeInsetsGeometry? padding;
  final Clip clipBehavior;
  final Widget child;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Container(
      width: width,
      constraints: constraints,
      padding: padding,
      clipBehavior: clipBehavior,
      decoration: BoxDecoration(
        color: ws.surface,
        borderRadius: BorderRadius.circular(WsMetrics.radiusLg),
        boxShadow: ws.shadow,
      ),
      child: child,
    );
  }
}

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
    this.trailing,
    this.checked = false,
    this.danger = false,
    this.disabledReason,
  }) : child = null;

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
       danger = false;

  final Key? key;
  final String? label;
  final Widget? child;
  final VoidCallback? onTap;
  final IconData? icon;
  final Widget? leading;
  final String? detail;
  final Widget? trailing;
  final bool checked;
  final bool danger;
  final String? disabledReason;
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
  });

  static const _headingHeight = 26.0;
  static const _dividerHeight = 2 * WsMetrics.space1 + 1;

  static double heightOf(List<MenuEntry> entries) {
    var height = 2 * WsMetrics.space1;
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

  @override
  State<Menu> createState() => _MenuState();
}

class _MenuState extends State<Menu> {
  late final _focus = FocusNode(debugLabel: 'Menu', onKeyEvent: _key);
  final _rows = <int, GlobalKey>{};
  int? _highlight;

  bool get _owned => widget.highlight == null;
  bool get _keyed => widget.keys ?? _owned;
  int? get _at => widget.highlight ?? _highlight;

  @override
  void initState() {
    super.initState();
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
      _reveal(index);
    }
  }

  @override
  void dispose() {
    _focus.dispose();
    super.dispose();
  }

  bool _actionable(int index) {
    final entry = widget.entries[index];
    return entry is MenuRow && entry.onTap != null;
  }

  int? _step(int by) {
    final count = widget.entries.length;
    var at = _at ?? (by > 0 ? -1 : count);
    for (var tries = 0; tries < count; tries++) {
      at = (at + by) % count;
      if (_actionable(at)) return at;
    }
    return _at;
  }

  int? _edge({required bool last}) {
    final count = widget.entries.length;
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

  void _reveal(int index) => WidgetsBinding.instance.addPostFrameCallback((_) {
    final context = _rows[index]?.currentContext;
    if (mounted && context != null) Scrollable.ensureVisible(context);
  });

  void _move(int? index) {
    if (index == null) return;
    _highlightAt(index);
    _reveal(index);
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
      case LogicalKeyboardKey.enter || LogicalKeyboardKey.numpadEnter:
        final at = _at;
        if (event is! KeyRepeatEvent &&
            at != null &&
            at < widget.entries.length) {
          if (widget.entries[at] case MenuRow(onTap: final tap?)) tap();
        }
      default:
        return KeyEventResult.ignored;
    }
    return KeyEventResult.handled;
  }

  Widget _row(BuildContext context, int index, MenuRow row) {
    final ws = context.ws;
    final enabled = row.onTap != null;
    final tint = row.danger ? ws.danger : null;
    final reason = row.disabledReason;
    final shown = MouseRegion(
      onEnter: (_) {
        if (_actionable(index)) _highlightAt(index);
      },
      child: GestureDetector(
        behavior: HitTestBehavior.opaque,
        onTap: row.onTap,
        child: Opacity(
          opacity: enabled ? 1 : 0.45,
          child: Container(
            key: row.key,
            height: WsMetrics.rowMenu,
            padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space3),
            decoration: BoxDecoration(
              color: enabled && index == _at ? ws.hover : null,
              borderRadius: BorderRadius.circular(WsMetrics.radiusMd),
            ),
            child: Row(
              spacing: WsMetrics.space3,
              children: [
                if (row.leading case final leading?)
                  leading
                else if (row.icon case final icon?)
                  Icon(
                    icon,
                    size: WsMetrics.iconMd,
                    color: tint ?? ws.textMuted,
                  ),
                Expanded(
                  child:
                      row.child ??
                      Row(
                        spacing: WsMetrics.space2,
                        children: [
                          Flexible(
                            child: Text(
                              row.label!,
                              maxLines: 1,
                              overflow: TextOverflow.ellipsis,
                              style: TextStyle(
                                fontSize: WsMetrics.fsUi,
                                color: tint ?? ws.text,
                              ),
                            ),
                          ),
                          if (row.detail case final detail?)
                            Flexible(
                              child: Text(
                                detail,
                                maxLines: 1,
                                overflow: TextOverflow.ellipsis,
                                style: TextStyle(
                                  fontSize: WsMetrics.fsSmall,
                                  color: ws.textFaint,
                                ),
                              ),
                            ),
                        ],
                      ),
                ),
                ?row.trailing,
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

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final list = Padding(
      padding: const EdgeInsets.all(WsMetrics.space1),
      child: LayoutBuilder(
        builder: (context, constraints) {
          final column = Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              for (final (index, entry) in widget.entries.indexed)
                KeyedSubtree(
                  key: _rows.putIfAbsent(index, GlobalKey.new),
                  child: switch (entry) {
                    MenuRow() => _row(context, index, entry),
                    MenuHeading(:final text) => Padding(
                      padding: const EdgeInsets.fromLTRB(
                        WsMetrics.space3,
                        WsMetrics.space2,
                        WsMetrics.space3,
                        WsMetrics.space1,
                      ),
                      child: Text(
                        text,
                        style: TextStyle(
                          fontSize: WsMetrics.fsSmall,
                          color: ws.textFaint,
                        ),
                      ),
                    ),
                    MenuWidget(:final child) => child,
                    MenuDivider() => Padding(
                      padding: const EdgeInsets.symmetric(
                        vertical: WsMetrics.space1,
                      ),
                      child: Divider(height: 1, thickness: 1, color: ws.border),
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

Future<T?> showMenuAt<T>(
  BuildContext context,
  Offset at,
  List<MenuEntry> Function(ValueChanged<T> choose) entries, {
  double width = 200,
  Listenable? listenable,
}) => Navigator.of(context).push<T>(
  _MenuRoute<T>(at: at, width: width, entries: entries, listenable: listenable),
);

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
  ) => CustomSingleChildLayout(
    delegate: _MenuPlacement(at),
    child: Material(
      type: MaterialType.transparency,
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
  _MenuPlacement(this.at);

  final Offset at;

  @override
  Offset getPositionForChild(Size size, Size childSize) => Offset(
    math.max(0, math.min(at.dx, size.width - childSize.width)),
    math.max(0, math.min(at.dy, size.height - childSize.height)),
  );

  @override
  bool shouldRelayout(_MenuPlacement old) => old.at != at;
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
    this.enabled = true,
    this.width = 200,
    this.listenable,
  });

  final Widget? child;
  final IconData? icon;
  final Widget Function(VoidCallback? open)? trigger;
  final List<MenuEntry> Function(ValueChanged<T> choose) entries;
  final ValueChanged<T>? onSelected;
  final String? tooltip;
  final bool enabled;
  final double width;
  final Listenable? listenable;

  @override
  State<MenuButton<T>> createState() => MenuButtonState<T>();
}

class MenuButtonState<T> extends State<MenuButton<T>> {
  void show() {
    final box = context.findRenderObject()! as RenderBox;
    unawaited(
      showMenuAt<T>(
        context,
        box.localToGlobal(Offset(0, box.size.height)),
        widget.entries,
        width: widget.width,
        listenable: widget.listenable,
      ).then((value) {
        if (value != null && mounted) widget.onSelected?.call(value);
      }),
    );
  }

  @override
  Widget build(BuildContext context) {
    final onTap = widget.enabled ? show : null;
    if (widget.trigger case final trigger?) return trigger(onTap);
    if (widget.icon case final icon?) {
      return LiquidIconButton(
        icon: icon,
        tooltip: widget.tooltip ?? '',
        onPressed: onTap,
      );
    }
    final trigger = GestureDetector(
      behavior: HitTestBehavior.opaque,
      onTap: onTap,
      child: widget.child,
    );
    return switch (widget.tooltip) {
      final tooltip? => Tooltip(message: tooltip, child: trigger),
      null => trigger,
    };
  }
}

class LiquidIconButton extends StatefulWidget {
  const LiquidIconButton({
    super.key,
    required this.icon,
    required this.tooltip,
    required this.onPressed,
    this.semanticsLabel,
    this.caption,
    this.on = false,
    this.disabledReason,
    this.focusNode,
  }) : assert(
         onPressed != null || disabledReason != null,
         'A disabled button says why',
       );

  final IconData icon;
  final String tooltip;
  final VoidCallback? onPressed;
  final String? semanticsLabel;
  final String? caption;
  final bool on;
  final String? disabledReason;
  final FocusNode? focusNode;

  @override
  State<LiquidIconButton> createState() => _LiquidIconButtonState();
}

class _LiquidIconButtonState extends State<LiquidIconButton> {
  var _focused = false;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final enabled = widget.onPressed != null;
    final on = widget.on;
    final button = Semantics(
      button: true,
      enabled: enabled,
      selected: on,
      label: widget.semanticsLabel ?? widget.tooltip,
      child: Material(
        type: MaterialType.transparency,
        child: InkWell(
          onTap: widget.onPressed,
          focusNode: widget.focusNode,
          onFocusChange: (focused) => setState(() => _focused = focused),
          borderRadius: BorderRadius.circular(WsMetrics.radiusMd),
          child: Container(
            width: WsMetrics.rowMenu,
            height: WsMetrics.rowMenu,
            alignment: Alignment.center,
            decoration: BoxDecoration(
              color: on ? ws.accentSubtle : null,
              borderRadius: BorderRadius.circular(WsMetrics.radiusMd),
              border: _focused
                  ? Border.all(color: ws.focus, width: WsMetrics.focusWidth)
                  : null,
            ),
            child: Stack(
              alignment: Alignment.center,
              children: [
                Icon(
                  widget.icon,
                  size: WsMetrics.iconMd,
                  color: on ? ws.accent : ws.textMuted,
                ),
                if (widget.caption case final caption?)
                  Positioned(
                    right: 0,
                    bottom: 0,
                    child: Text(
                      caption,
                      style: TextStyle(
                        fontSize: WsMetrics.fsCaption,
                        color: ws.textFaint,
                      ),
                    ),
                  ),
              ],
            ),
          ),
        ),
      ),
    );
    final tip = Tooltip(
      message: enabled ? widget.tooltip : widget.disabledReason!,
      child: button,
    );
    return enabled ? tip : Opacity(opacity: 0.45, child: tip);
  }
}

class InputCard extends StatelessWidget {
  const InputCard({
    super.key,
    this.ring,
    required this.padding,
    required this.child,
  });

  final Color? ring;
  final EdgeInsetsGeometry padding;
  final Widget child;

  @override
  Widget build(BuildContext context) => Container(
    decoration: BoxDecoration(
      color: context.ws.surface,
      borderRadius: BorderRadius.circular(WsMetrics.radiusXl),
      boxShadow: [
        if (ring case final ring?) BoxShadow(color: ring, spreadRadius: 1),
        ...context.ws.shadow,
      ],
    ),
    padding: padding,
    child: Material(type: MaterialType.transparency, child: child),
  );
}

bool writeText(TextEditingController controller, TextEditingValue value) {
  if (controller.text != value.text) {
    controller.value = value;
    return true;
  }
  if (value.selection.isValid) controller.selection = value.selection;
  return false;
}

TextEditingController adoptController(
  TextEditingController previous, {
  VoidCallback? listener,
  TextEditingController Function(TextEditingValue value)? create,
}) {
  if (listener != null) previous.removeListener(listener);
  final fresh = (create ?? TextEditingController.fromValue)(previous.value);
  if (listener != null) fresh.addListener(listener);
  WidgetsBinding.instance.addPostFrameCallback((_) => previous.dispose());
  return fresh;
}

Size measureText(String text, TextStyle style, TextScaler scaler) {
  final painter = TextPainter(
    text: TextSpan(text: text, style: style),
    textDirection: TextDirection.ltr,
    textScaler: scaler,
  )..layout();
  final size = painter.size;
  painter.dispose();
  return size;
}

Widget composingField(TextEditingController controller, Widget field) => Focus(
  canRequestFocus: false,
  skipTraversal: true,
  onKeyEvent: (_, _) => controller.value.composing.isCollapsed
      ? KeyEventResult.ignored
      : KeyEventResult.skipRemainingHandlers,
  child: field,
);

const activateKeys = <ShortcutActivator, Intent>{
  SingleActivator(LogicalKeyboardKey.enter): ActivateIntent(),
  SingleActivator(LogicalKeyboardKey.space): ActivateIntent(),
};

class Segments<T> extends StatelessWidget {
  const Segments({
    super.key,
    required this.options,
    required this.selected,
    required this.onSelect,
    this.dense = false,
  });

  final List<(T, String)> options;
  final T selected;
  final ValueChanged<T> onSelect;

  final bool dense;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Container(
      padding: const EdgeInsets.all(2),
      decoration: BoxDecoration(
        color: ws.subtle,
        border: Border.all(color: ws.borderStrong),
        borderRadius: BorderRadius.circular(WsMetrics.radiusLg),
      ),
      child: Material(
        type: MaterialType.transparency,
        child: Row(
          mainAxisSize: MainAxisSize.min,
          children: [
            for (final (value, label) in options)
              _Segment(
                label: label,
                selected: value == selected,
                dense: dense,
                onTap: () => onSelect(value),
              ),
          ],
        ),
      ),
    );
  }
}

class _Segment extends StatelessWidget {
  const _Segment({
    required this.label,
    required this.selected,
    required this.dense,
    required this.onTap,
  });

  final String label;
  final bool selected;
  final bool dense;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Semantics(
      selected: selected,
      inMutuallyExclusiveGroup: true,
      child: Shortcuts(
        shortcuts: activateKeys,
        child: InkWell(
          onTap: onTap,
          borderRadius: BorderRadius.circular(WsMetrics.radiusMd),
          child: Ink(
            height: dense ? 20 : 24,
            padding: EdgeInsets.symmetric(
              horizontal: dense ? WsMetrics.space2 : WsMetrics.space4,
            ),
            decoration: selected
                ? BoxDecoration(
                    color: ws.accentSubtle,
                    borderRadius: BorderRadius.circular(WsMetrics.radiusMd),
                  )
                : null,
            child: Center(
              widthFactor: 1,
              child: Text(
                label,
                style: TextStyle(
                  fontSize: dense ? WsMetrics.fsCaption : WsMetrics.fsCompact,
                  color: selected ? ws.accent : ws.textMuted,
                  fontWeight: selected
                      ? WsMetrics.fwMedium
                      : WsMetrics.fwRegular,
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }
}
