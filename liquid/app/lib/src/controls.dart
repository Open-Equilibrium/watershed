import 'dart:async';

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';

import 'addressed_text.dart';
import 'app_locale.dart';
import 'editing/line_field.dart' show inTextField;
import 'shortcuts/keymap.dart';
import 'shortcuts/shortcut_reveal.dart';
import 'theme/glass.dart';
import 'theme/icons.dart';
import 'theme/theme.dart';
import 'theme/tokens.g.dart';
import 'owns.dart';

const double readingWidth = WsMetrics.widthReading;

class const SettingsSectionTitle(final String title, {super.key})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Padding(
    padding: const .only(bottom: WsMetrics.space3),
    child: Text(
      title,
      style: smallStyle(context.ws.textMuted, WsMetrics.fwMedium),
    ),
  );
}

class const Hint(final String text, {super.key}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    if (text.isEmpty || !ShortcutReveal.shown(context)) {
      return const SizedBox.shrink();
    }
    return SizedBox.shrink(
      child: OverflowBox(
        alignment: .centerLeft,
        maxWidth: .infinity,
        maxHeight: .infinity,
        child: KeyBadge(text),
      ),
    );
  }
}

class const KeyBadge(final String text, {super.key}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Container(
      padding: const .symmetric(horizontal: WsMetrics.space1),
      decoration: BoxDecoration(
        color: ws.text,
        borderRadius: .circular(WsMetrics.radius),
        boxShadow: ws.shadow,
      ),
      child: Text(
        shownKeys(text),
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

const answerStands = Duration(milliseconds: 500);

bool shownWhole(BuildContext context) {
  final place = context.findRenderObject()! as RenderBox;
  final view = RenderAbstractViewport.maybeOf(place) as RenderBox?;
  if (view == null) return true;
  final at = place.localToGlobal(.zero, ancestor: view) & place.size;
  if (at.top > -1 && at.bottom < view.size.height + 1) return true;
  unawaited(Scrollable.ensureVisible(context));
  return false;
}

class const FocusableButtons({super.key, required final Widget child})
    extends StatelessWidget {
  static final _presses = _Presses();

  static bool around(BuildContext context) =>
      context.findAncestorWidgetOfExactType<FocusableButtons>() != null;

  @override
  Widget build(BuildContext context) => Focus(
    canRequestFocus: false,
    skipTraversal: true,
    onKeyEvent: (_, event) {
      _presses.held = event is KeyRepeatEvent;
      return .ignored;
    },
    child: Actions(
      dispatcher: _presses,
      actions: const {},
      child: _Standing(child: child),
    ),
  );
}

class _Presses() extends ActionDispatcher {
  var held = false;

  @override
  (bool, Object?) invokeActionIfEnabled(
    Action<Intent> action,
    Intent intent, [
    BuildContext? context,
  ]) =>
      (intent is ActivateIntent || intent is ButtonActivateIntent) &&
          (held || context != null && !shownWhole(context))
      ? (true, null)
      : super.invokeActionIfEnabled(action, intent, context);
}

class const _Standing({required super.child})
    extends SingleChildRenderObjectWidget {
  @override
  RenderObject createRenderObject(BuildContext context) => _RenderStanding();
}

class _RenderStanding() extends RenderProxyBox {
  Rect? _place;
  Timer? _still;
  var _followed = false;

  @override
  void attach(PipelineOwner owner) {
    super.attach(owner);
    GestureBinding.instance.pointerRouter.addGlobalRoute(_pressed);
    _place = null;
    if (!_followed) _follow();
  }

  @override
  void detach() {
    GestureBinding.instance.pointerRouter.removeGlobalRoute(_pressed);
    _still?.cancel();
    super.detach();
  }

  void _follow() {
    _followed = true;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      _followed = false;
      if (!attached) return;
      _follow();
      if (!hasSize) return;
      final place = localToGlobal(.zero) & size;
      if (place == _place) return;
      _place = place;
      _wait();
    });
  }

  void _wait() {
    _still?.cancel();
    _still = Timer(answerStands, markNeedsPaint);
  }

  void _pressed(PointerEvent event) {
    if (event is PointerDownEvent) _wait();
  }

  @override
  bool hitTest(BoxHitTestResult result, {required Offset position}) {
    if (_place != null && !_still!.isActive) {
      return super.hitTest(result, position: position);
    }
    if (!size.contains(position)) return false;
    result.add(BoxHitTestEntry(this, position));
    return true;
  }
}

abstract class const _Button({
  super.key,
  required final String label,
  required final VoidCallback? onPressed,
  final IconData? icon,
  final String? shortcut,
  final FocusNode? focusNode,
  final String? semanticsLabel,
  final String? disabledReason,
  final double height = WsMetrics.sizeButton,
  final bool focusable = false,
  final bool autofocus = false,
}) extends StatelessWidget {
  this
    : assert(
        onPressed != null || disabledReason != null,
        'A disabled button says why',
      );

  FontWeight get _weight => WsMetrics.fwMedium;

  Color _foreground(WsPalette ws);

  Color? _background(WsPalette ws) => null;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final enabled = onPressed != null;
    final color = enabled ? _foreground(ws) : ws.textDisabled;
    final fill = _background(ws);
    final button = Semantics(
      container: true,
      button: true,
      enabled: enabled,
      expanded: MenuOpen.of(context),
      label: semanticsLabel,
      child: _Pressable(
        onTap: onPressed,
        focusNode: focusNode,
        autofocus: autofocus,
        canRequestFocus:
            focusable ||
            focusNode != null ||
            ActionDialog.startsOnCancel(context) ||
            FocusableButtons.around(context),
        shape: const StadiumBorder(),
        fill: fill == null || enabled ? fill : ws.hoverCard,
        child: Container(
          height: height,
          padding: const .symmetric(horizontal: buttonPadding),
          child: Row(
            mainAxisSize: .min,
            mainAxisAlignment: .center,
            children: [
              if (icon case final icon?) ...[
                Icon(icon, size: WsMetrics.iconMd, color: color),
                const SizedBox(width: WsMetrics.space2),
              ],
              Flexible(
                child: ExcludeSemantics(
                  excluding: semanticsLabel != null,
                  child: OneLine(
                    label,
                    _buttonLabel.copyWith(color: color, fontWeight: _weight),
                  ),
                ),
              ),
            ],
          ),
        ),
      ),
    );
    if (!enabled) return Tooltip(message: disabledReason!, child: button);
    final hint = shortcut;
    if (hint == null || hint.isEmpty || !ShortcutReveal.shown(context)) {
      return button;
    }
    return BadgedAction(hint: hint, child: button);
  }
}

class const _Pressable({
  required final VoidCallback? onTap,
  required final ShapeBorder shape,
  required final Widget child,
  final Color? fill,
  final FocusNode? focusNode,
  final bool canRequestFocus = true,
  final bool autofocus = false,
}) extends StatefulWidget {
  @override
  State<_Pressable> createState() => _PressableState();
}

class _PressableState() extends State<_Pressable> {
  var _hovered = false;
  var _focused = false;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final enabled = widget.onTap != null;
    return Material(
      type: .transparency,
      child: InkWell(
        onTap: widget.onTap,
        focusNode: widget.focusNode,
        autofocus: widget.autofocus,
        canRequestFocus: widget.canRequestFocus,
        customBorder: widget.shape,
        overlayColor: const WidgetStatePropertyAll(Colors.transparent),
        onHover: (hovered) => setState(() => _hovered = hovered),
        onFocusChange: (focused) => setState(() => _focused = focused),
        child: FocusRing(
          shown: _focused,
          shape: widget.shape,
          child: DecoratedBox(
            decoration: ShapeDecoration(
              shape: widget.shape,
              color: widget.fill ?? (enabled && _hovered ? ws.hoverCard : null),
            ),
            child: widget.child,
          ),
        ),
      ),
    );
  }
}

class const MenuOpen({
  super.key,
  required final bool open,
  required super.child,
}) extends InheritedWidget {
  static bool? of(BuildContext context) =>
      context.dependOnInheritedWidgetOfExactType<MenuOpen>()?.open;

  @override
  bool updateShouldNotify(MenuOpen old) => old.open != open;
}

class const InkButton({
  super.key,
  super.onTap,
  super.onSecondaryTap,
  super.onSecondaryTapUp,
  super.onLongPress,
  super.onFocusChange,
  super.focusNode,
  super.canRequestFocus,
  super.borderRadius,
  super.customBorder,
  super.hoverColor,
  super.focusColor,
  super.highlightColor,
  super.splashColor,
  super.child,
  final String? label,
  final bool? selected,
  final bool? expanded,
  final bool button = true,
}) extends InkWell {
  @override
  Widget build(BuildContext context) => Semantics(
    button: button && onTap != null,
    label: label,
    selected: selected,
    expanded: expanded ?? (onTap == null ? null : MenuOpen.of(context)),
    child: super.build(context),
  );
}

class TapButton({
  super.key,
  super.behavior = .opaque,
  super.excludeFromSemantics,
  super.onTap,
  super.onSecondaryTap,
  super.onSecondaryTapUp,
  super.onLongPress,
  super.onLongPressStart,
  super.child,
  final String? label,
  final bool? selected,
  final bool? expanded,
  final bool button = true,
}) extends GestureDetector {
  @override
  Widget build(BuildContext context) => Semantics(
    button: button && onTap != null && !excludeFromSemantics,
    label: label,
    selected: selected,
    expanded: expanded ?? (onTap == null ? null : MenuOpen.of(context)),
    child: super.build(context),
  );
}

List<BoxShadow> focusRing(WsPalette ws) => [
  BoxShadow(color: ws.focus, spreadRadius: 2 * WsMetrics.focusWidth),
  BoxShadow(color: ws.card, spreadRadius: WsMetrics.focusWidth),
];

class const OneLine(final String text, final TextStyle? style, {super.key})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) =>
      Text(text, maxLines: 1, overflow: .ellipsis, style: style);
}

class const ActionLink(
  final String label, {
  super.key,
  required final VoidCallback onTap,
  final FocusNode? focusNode,
  final String? semanticsLabel,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Semantics(
    container: true,
    button: true,
    label: semanticsLabel,
    child: InkWell(
      onTap: onTap,
      focusNode: focusNode,
      borderRadius: .circular(WsMetrics.radius),
      child: Text(
        label,
        semanticsLabel: semanticsLabel == null ? null : '',
        style: smallStyle(context.ws.accent),
      ),
    ),
  );
}

class const SmallIcon(final IconData? icon, final Color? color, {super.key})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) =>
      Icon(icon, size: WsMetrics.iconSm, color: color);
}

InputDecoration searchDecoration(
  WsPalette ws,
  String hint, {
  bool icon = true,
}) => InputDecoration(
  isDense: true,
  hintText: hint,
  prefixIcon: icon ? SmallIcon(LucideIcons.search, ws.textFaint) : null,
  prefixIconConstraints: icon ? const BoxConstraints(minWidth: 28) : null,
  border: OutlineInputBorder(borderRadius: .circular(WsMetrics.radius)),
);

class const ColourDot(
  final Color colour, {
  super.key,
  final double size = 8,
  final double? radius,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Container(
    width: size,
    height: size,
    decoration: BoxDecoration(
      color: colour,
      borderRadius: .circular(radius ?? size / 2),
    ),
  );
}

class const ChromeButton({
  super.key,
  required final String label,
  required final VoidCallback onPressed,
  required final Widget Function(
    BuildContext context,
    bool hovered,
    bool focused,
  )
  builder,
  final String? tooltip,
  final bool? selected,
  final bool? expanded,
  final FocusNode? focusNode,
  final MouseCursor cursor = SystemMouseCursors.click,
}) extends StatefulWidget {
  @override
  State<ChromeButton> createState() => _ChromeButtonState();
}

class _ChromeButtonState() extends State<ChromeButton> {
  var _hovered = false;
  var _focused = false;

  @override
  Widget build(BuildContext context) {
    final button = Semantics(
      button: true,
      selected: widget.selected,
      expanded: widget.expanded ?? MenuOpen.of(context),
      label: widget.label,
      onTap: widget.onPressed,
      child: ExcludeSemantics(
        child: FocusableActionDetector(
          focusNode: widget.focusNode,
          mouseCursor: widget.cursor,
          onShowHoverHighlight: (hovered) => setState(() => _hovered = hovered),
          onShowFocusHighlight: (focused) => setState(() => _focused = focused),
          actions: {
            ActivateIntent: CallbackAction<ActivateIntent>(
              onInvoke: (_) => widget.onPressed(),
            ),
          },
          child: GestureDetector(
            behavior: .opaque,
            onTap: widget.onPressed,
            child: widget.builder(context, _hovered, _focused),
          ),
        ),
      ),
    );
    return switch (widget.tooltip) {
      final tip? => Tooltip(message: tip, child: button),
      null => button,
    };
  }
}

class const FocusRing({
  super.key,
  required final bool shown,
  required final ShapeBorder shape,
  required final Widget child,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => CustomPaint(
    painter: shown ? _FocusRingPainter(shape, context.ws.focus) : null,
    child: child,
  );
}

class const _FocusRingPainter(final ShapeBorder shape, final Color color)
    extends CustomPainter {
  static const _centre = WsMetrics.focusWidth * 1.5;

  @override
  void paint(Canvas canvas, Size size) {
    canvas.drawPath(
      shape.getOuterPath((Offset.zero & size).inflate(_centre)),
      Paint()
        ..color = color
        ..style = .stroke
        ..strokeWidth = WsMetrics.focusWidth,
    );
  }

  @override
  bool shouldRepaint(_FocusRingPainter old) =>
      old.shape != shape || old.color != color;
}

class const BadgedAction({
  super.key,
  required final String hint,
  required final Widget child,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Stack(
    clipBehavior: .none,
    fit: .passthrough,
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

class const DisabledAction({
  super.key,
  required final String reason,
  required final Widget child,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Tooltip(
    message: reason,
    child: Opacity(opacity: 0.45, child: child),
  );
}

const _buttonLabel = TextStyle(fontSize: WsMetrics.fsCompact);
const buttonPadding = 10.0;

class const PrimaryButton({
  super.key,
  required super.label,
  required super.onPressed,
  super.shortcut,
  super.focusNode,
  super.semanticsLabel,
  super.disabledReason,
  super.focusable,
  super.autofocus,
}) extends _Button {
  @override
  FontWeight get _weight => WsMetrics.fwSemibold;

  @override
  Color _foreground(WsPalette ws) => ws.onKey;

  @override
  Color _background(WsPalette ws) => ws.key;
}

class const DangerButton({
  super.key,
  required super.label,
  required super.onPressed,
  super.disabledReason,
}) extends _Button {
  @override
  Color _foreground(WsPalette ws) => ws.onAccent;

  @override
  Color _background(WsPalette ws) => ws.danger;
}

class const DangerDialog({
  super.key,
  required final String title,
  required final List<Widget> children,
  final String? action,
  final bool cancelFirst = false,
}) extends StatelessWidget {
  static TextStyle text(BuildContext context) => TextStyle(
    color: context.ws.textMuted,
    fontSize: WsMetrics.fsCompact,
    height: WsMetrics.lhCompact / WsMetrics.fsCompact,
  );

  @override
  Widget build(BuildContext context) => ActionDialog(
    title: title,
    cancelled: false,
    cancelFirst: cancelFirst,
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

class const ActionDialog({
  super.key,
  required final String title,
  required final List<Widget> children,
  required final List<Widget> actions,
  final Object? cancelled,
  final String? dismiss,
  final bool dismissible = true,
  final String? dismissReason,
  final bool cancelFirst = false,
  final bool primaryDismiss = false,
  final double width = 520,
}) extends StatelessWidget {
  static bool startsOnCancel(BuildContext context) =>
      context.findAncestorWidgetOfExactType<ActionDialog>()?.cancelFirst ??
      false;

  VoidCallback? get _main => switch (actions.firstOrNull) {
    _ when cancelFirst => null,
    PrimaryButton(:final onPressed) ||
    DangerButton(:final onPressed) => onPressed,
    _ => null,
  };

  KeyEventResult _enter(KeyEvent event) {
    final main = _main;
    final focus = FocusManager.instance.primaryFocus?.context;
    final field = focus?.findAncestorWidgetOfExactType<EditableText>();
    if (main == null ||
        event is! KeyDownEvent ||
        event.logicalKey != .enter ||
        (field == null
            ? inTextField(focus) ||
                  focus != null &&
                      Actions.maybeFind<ActivateIntent>(focus) != null
            : field.maxLines != 1)) {
      return .ignored;
    }
    main();
    return .handled;
  }

  @override
  Widget build(BuildContext context) => CallbackShortcuts(
    bindings: {
      if (dismissible)
        const Keys(.escape).activator: () =>
            Navigator.of(context).pop(cancelled),
    },
    child: PopScope(
      canPop: dismissible,
      child: FocusScope(
        autofocus: !cancelFirst,
        onKeyEvent: (_, event) => _enter(event),
        child: Dialog(
          backgroundColor: Colors.transparent,
          elevation: 0,
          child: FloatingPanel(
            constraints: BoxConstraints(maxWidth: width),
            padding: const .all(WsMetrics.space5),
            child: Material(
              type: .transparency,
              child: Column(
                mainAxisSize: .min,
                crossAxisAlignment: .stretch,
                spacing: WsMetrics.space4,
                children: [
                  Flexible(
                    child: SingleChildScrollView(
                      child: Column(
                        mainAxisSize: .min,
                        crossAxisAlignment: .stretch,
                        spacing: WsMetrics.space4,
                        children: [
                          Text(
                            title,
                            style: Theme.of(context).textTheme.titleSmall
                                ?.copyWith(fontWeight: WsMetrics.fwSemibold),
                          ),
                          ...children,
                        ],
                      ),
                    ),
                  ),
                  OverflowBar(
                    alignment: .end,
                    spacing: WsMetrics.space3,
                    overflowSpacing: WsMetrics.space3,
                    overflowDirection: .up,
                    children: [
                      if (primaryDismiss && dismissible)
                        PrimaryButton(
                          label: dismiss ?? 'Cancel',
                          autofocus: cancelFirst,
                          focusable: true,
                          onPressed: () => Navigator.of(context).pop(cancelled),
                        )
                      else
                        SecondaryButton(
                          label:
                              dismiss ?? (actions.isEmpty ? 'Close' : 'Cancel'),
                          shortcut: 'esc',
                          onPressed: dismissible
                              ? () => Navigator.of(context).pop(cancelled)
                              : null,
                          disabledReason: dismissReason,
                          autofocus: cancelFirst,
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

class const LargeDialog({
  super.key,
  required final VoidCallback onClose,
  final AlignmentGeometry alignment = .center,
  required final Widget child,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => CallbackShortcuts(
    bindings: {const SingleActivator(.escape): onClose},
    child: Stack(
      children: [
        Positioned.fill(
          child: CloseArea(onClose: onClose, colour: context.ws.scrim),
        ),
        Align(alignment: alignment, child: child),
      ],
    ),
  );
}

class const ListWithDetail({
  super.key,
  required final double width,
  required final Widget list,
  required final Widget detail,
  final bool listLast = false,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => LayoutBuilder(
    builder: (context, room) {
      final line = context.ws.border;
      if (room.maxWidth < width + 280) {
        return Column(
          crossAxisAlignment: .stretch,
          children: [
            SizedBox(height: room.maxHeight * 0.45, child: list),
            Divider(height: 1, color: line),
            Expanded(child: detail),
          ],
        );
      }
      final side = SizedBox(width: width, child: list);
      return Row(
        crossAxisAlignment: .stretch,
        children: [
          if (!listLast) side,
          if (!listLast) VerticalDivider(width: 1, color: line),
          Expanded(child: detail),
          if (listLast) VerticalDivider(width: 1, color: line),
          if (listLast) side,
        ],
      );
    },
  );
}

class const CloseArea({
  super.key,
  required final VoidCallback onClose,
  final Color colour = Colors.transparent,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Semantics(
    container: true,
    button: true,
    label: closeArea,
    child: GestureDetector(
      behavior: .opaque,
      onTap: onClose,
      child: ColoredBox(color: colour),
    ),
  );
}

class const LoadingRow({super.key}) extends StatefulWidget {
  @override
  State<LoadingRow> createState() => _LoadingRowState();
}

class _LoadingRowState() extends State<LoadingRow> {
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
              padding: const .symmetric(horizontal: WsMetrics.space3),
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

class const WarningNotice(
  final String text, {
  super.key,
  final bool danger = false,
  final bool info = false,
  final List<Widget> actions = const [],
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final style = TextStyle(
      color: info
          ? ws.textMuted
          : danger
          ? ws.danger
          : ws.warning,
      fontSize: WsMetrics.fsCompact,
    );
    final shown = isAddressed(text)
        ? SelectableText.rich(
            TextSpan(children: addressedSpans(context, text)),
            style: style,
          )
        : SelectableText(text, style: style);
    return Container(
      padding: const .symmetric(
        horizontal: WsMetrics.space4,
        vertical: WsMetrics.space3,
      ),
      decoration: BoxDecoration(
        color: info
            ? ws.subtle
            : danger
            ? ws.dangerSubtle
            : ws.warningSubtle,
        borderRadius: .circular(WsMetrics.radius),
      ),
      child: actions.isEmpty
          ? shown
          : Column(
              crossAxisAlignment: .start,
              spacing: WsMetrics.space2,
              children: [
                shown,
                Wrap(
                  spacing: WsMetrics.space2,
                  runSpacing: WsMetrics.space2,
                  crossAxisAlignment: .center,
                  children: actions,
                ),
              ],
            ),
    );
  }
}

class const SecondaryButton({
  super.key,
  required super.label,
  required super.onPressed,
  super.icon,
  super.shortcut,
  final Color? color,
  super.focusNode,
  super.semanticsLabel,
  super.disabledReason,
  super.focusable,
  super.autofocus,
  final Color? background,
  super.height,
}) extends _Button {
  @override
  Color _foreground(WsPalette ws) => color ?? ws.textMuted;

  @override
  Color? _background(WsPalette ws) => background;
}

class const GhostButton({
  super.key,
  required super.label,
  required VoidCallback super.onPressed,
  super.icon,
  super.focusNode,
  final bool on = false,
  super.semanticsLabel,
  super.focusable,
}) extends _Button {
  @override
  Color _foreground(WsPalette ws) => on ? ws.accent : ws.textMuted;

  @override
  Color? _background(WsPalette ws) => on ? ws.accentSubtle : null;
}

class const FloatingPanel({
  super.key,
  final double? width,
  final BoxConstraints? constraints,
  final EdgeInsetsGeometry? padding,
  final GlassRim rim = .neutral,
  required final Widget child,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Container(
    width: width,
    constraints: constraints,
    child: Glass(
      rim: rim,
      child: switch (padding) {
        final padding? => Padding(padding: padding, child: child),
        null => child,
      },
    ),
  );
}

class const LiquidIconButton({
  super.key,
  required final IconData icon,
  required final String tooltip,
  required final VoidCallback? onPressed,
  final String? semanticsLabel,
  final String? caption,
  final Color? color,
  final ShapeBorder shape = const CircleBorder(),
  final bool canRequestFocus = true,
  final bool on = false,
  final bool spinning = false,
  final String? disabledReason,
  final FocusNode? focusNode,
  final double size = WsMetrics.sizeButton,
}) extends StatelessWidget {
  this
    : assert(
        onPressed != null || disabledReason != null,
        'A disabled button says why',
      );

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final enabled = onPressed != null;

    final glyph = Icon(
      icon,
      size: WsMetrics.iconMd,
      color: !enabled
          ? ws.textDisabled
          : on
          ? ws.accent
          : color ?? ws.textMuted,
    );
    final button = Semantics(
      button: true,
      enabled: enabled,
      selected: on,
      expanded: MenuOpen.of(context),
      label: semanticsLabel ?? tooltip,
      child: _Pressable(
        onTap: onPressed,
        focusNode: focusNode,
        shape: shape,
        canRequestFocus: canRequestFocus,
        fill: on && enabled ? ws.accentSubtle : null,
        child: SizedBox.square(
          dimension: size,
          child: Stack(
            alignment: .center,
            children: [
              spinning ? _Spin(child: glyph) : glyph,
              if (caption case final caption?)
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
    );
    return Tooltip(message: enabled ? tooltip : disabledReason!, child: button);
  }
}

class const SpinningIcon(final IconData icon, {super.key, final Color? color})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) => _Spin(child: SmallIcon(icon, color));
}

class const _Spin({required final Widget child}) extends StatefulWidget {
  @override
  State<_Spin> createState() => _SpinState();
}

class _SpinState()
    extends State<_Spin>
    with SingleTickerProviderStateMixin, Owns {
  late final _turns = own(
    AnimationController(vsync: this, duration: const Duration(seconds: 1)),
  );

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (MediaQuery.disableAnimationsOf(context)) {
      _turns.value = 0;
    } else {
      _turns.repeat();
    }
  }

  @override
  Widget build(BuildContext context) =>
      RotationTransition(turns: _turns, child: widget.child);
}

class const InputCard({
  super.key,
  final Color? ring,
  final GlassRim rim = .neutral,
  final bool composer = false,
  required final EdgeInsetsGeometry padding,
  required final Widget child,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => DecoratedBox(
    decoration: BoxDecoration(
      borderRadius: .circular(WsMetrics.radius),
      boxShadow: [
        if (ring case final ring?) BoxShadow(color: ring, spreadRadius: 1),
      ],
    ),
    child: Glass(
      rim: rim,
      composer: composer,
      child: Padding(
        padding: padding,
        child: Material(type: .transparency, child: child),
      ),
    ),
  );
}

class const SendButton({
  super.key,
  required final String label,
  required final VoidCallback? onPressed,
  final IconData icon = LucideIcons.arrowUp,
  final String? tooltip,
  final bool busy = false,
  final String? shortcut,
  final String? disabledReason,
}) extends StatelessWidget {
  this
    : assert(
        onPressed != null || disabledReason != null,
        'A disabled button says why',
      );

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final enabled = onPressed != null;
    final button = _RoundButton(
      label: label,
      tooltip: enabled ? tooltip ?? label : disabledReason!,
      fill: enabled ? ws.key : ws.hoverCard,
      onPressed: onPressed,
      child: busy
          ? SizedBox.square(
              dimension: WsMetrics.iconSm,
              child: CircularProgressIndicator(
                value: MediaQuery.disableAnimationsOf(context) ? 0.75 : null,
                strokeWidth: 1.5,
                color: ws.textMuted,
              ),
            )
          : Icon(
              icon,
              size: WsMetrics.iconMd,
              color: enabled ? ws.onKey : ws.textDisabled,
            ),
    );
    final hint = shortcut;
    if (!enabled ||
        hint == null ||
        hint.isEmpty ||
        !ShortcutReveal.shown(context)) {
      return button;
    }
    return BadgedAction(hint: hint, child: button);
  }
}

class const StopButton({
  super.key,
  required final VoidCallback? onPressed,
  final String shortcut = '',
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final stopping = onPressed == null;
    return Opacity(
      opacity: stopping ? 0.64 : 1,
      child: _RoundButton(
        label: stopping ? 'Stopping' : 'Stop generation',
        tooltip: stopping
            ? 'Stopping…'
            : shortcut.isEmpty
            ? 'Interrupt'
            : 'Interrupt ($shortcut)',
        fill: ws.danger,
        onPressed: onPressed,
        child: Container(
          width: 9,
          height: 9,
          decoration: BoxDecoration(
            color: ws.onKey,
            borderRadius: .circular(2),
          ),
        ),
      ),
    );
  }
}

class const _RoundButton({
  required final String label,
  required final String tooltip,
  required final Color fill,
  required final VoidCallback? onPressed,
  required final Widget child,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Tooltip(
    message: tooltip,
    child: Semantics(
      button: true,
      enabled: onPressed != null,
      label: label,
      child: _Pressable(
        onTap: onPressed,
        shape: const CircleBorder(),
        fill: fill,
        child: SizedBox.square(
          dimension: WsMetrics.sizeSend,
          child: Center(child: child),
        ),
      ),
    ),
  );
}

const activateKeys = <ShortcutActivator, Intent>{
  SingleActivator(.enter): ActivateIntent(),
  SingleActivator(.space): ActivateIntent(),
};

class const Segments<T>({
  super.key,
  required final List<(T, String)> options,
  required final T selected,
  required final ValueChanged<T> onSelect,
  final bool dense = false,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final segments = [
      for (final (value, label) in options)
        _Segment(
          label: label,
          selected: value == selected,
          dense: dense,
          onTap: () => onSelect(value),
        ),
    ];
    return Container(
      padding: const .all(2),
      decoration: BoxDecoration(
        color: ws.subtle,
        border: .all(color: ws.borderStrong),
        borderRadius: .circular(WsMetrics.radius),
      ),
      child: Material(
        type: .transparency,
        child: Wrap(children: segments),
      ),
    );
  }
}

class const _Segment({
  required final String label,
  required final bool selected,
  required final bool dense,
  required final VoidCallback onTap,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Semantics(
      checked: selected,
      inMutuallyExclusiveGroup: true,
      child: Shortcuts(
        shortcuts: activateKeys,
        child: InkWell(
          onTap: onTap,
          borderRadius: .circular(WsMetrics.radius),
          child: Ink(
            height: dense ? 20 : 24,
            padding: .symmetric(
              horizontal: dense ? WsMetrics.space2 : WsMetrics.space4,
            ),
            decoration: selected
                ? BoxDecoration(
                    color: ws.accentSubtle,
                    borderRadius: .circular(WsMetrics.radius),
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

class const ChipRow<T>({
  super.key,
  required final List<T> items,
  required final String Function(T item) label,
  required final String removeTooltip,
  required final ValueChanged<T> onRemove,
  final double maxWidth = 240,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Wrap(
      spacing: WsMetrics.space2,
      runSpacing: WsMetrics.space2,
      children: [
        for (final item in items)
          ConstrainedBox(
            constraints: BoxConstraints(maxWidth: maxWidth),
            child: Container(
              height: WsMetrics.heightChip,
              padding: const .only(
                left: WsMetrics.space3,
                right: WsMetrics.space1,
              ),
              decoration: BoxDecoration(
                border: .all(color: ws.rimChip),
                borderRadius: .circular(WsMetrics.radius),
              ),
              child: Row(
                mainAxisSize: .min,
                spacing: WsMetrics.space2,
                children: [
                  Flexible(
                    child: OneLine(
                      label(item),
                      TextStyle(fontSize: WsMetrics.fsCompact, color: ws.text),
                    ),
                  ),
                  Tooltip(
                    message: removeTooltip,
                    child: Semantics(
                      button: true,
                      label: removeTooltip,
                      child: _Pressable(
                        onTap: () => onRemove(item),
                        shape: const CircleBorder(),
                        child: SizedBox.square(
                          dimension: WsMetrics.iconMd + WsMetrics.space1,
                          child: Icon(
                            LucideIcons.x,
                            size: WsMetrics.iconSm,
                            color: ws.textMuted,
                          ),
                        ),
                      ),
                    ),
                  ),
                ],
              ),
            ),
          ),
      ],
    );
  }
}

class const LoadedDialog<T, R>({
  super.key,
  required final String title,
  required final Future<T> load,
  required final Widget Function(BuildContext context, T loaded) builder,
  final void Function(Object error)? onError,
  final R? Function(T loaded)? settle,
}) extends StatefulWidget {
  @override
  State<LoadedDialog<T, R>> createState() => _LoadedDialogState<T, R>();
}

class _LoadedDialogState<T, R>() extends State<LoadedDialog<T, R>> {
  @override
  void initState() {
    super.initState();
    unawaited(
      widget.load.then<void>((loaded) {
        final result = widget.settle?.call(loaded);
        if (result != null &&
            mounted &&
            (ModalRoute.of(context)?.isCurrent ?? false)) {
          Navigator.of(context).pop(result);
        }
      }, onError: (Object error) => widget.onError?.call(error)),
    );
  }

  @override
  Widget build(BuildContext context) => FutureBuilder<T>(
    future: widget.load,
    builder: (context, snapshot) {
      final done = snapshot.connectionState == .done;
      if (done && !snapshot.hasError) {
        final loaded = snapshot.data as T;
        if (widget.settle?.call(loaded) == null) {
          return widget.builder(context, loaded);
        }
      }
      return ActionDialog(
        title: widget.title,
        actions: const [],
        dismiss: 'Cancel',
        children: [if (!done) const LoadingRow()],
      );
    },
  );
}
