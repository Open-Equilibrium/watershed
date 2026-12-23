import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'shortcuts/keymap.dart';
import 'shortcuts/shortcut_reveal.dart';
import 'theme/glass.dart';
import 'theme/icons.dart';
import 'theme/theme.dart';
import 'theme/tokens.g.dart';

const double readingWidth = WsMetrics.widthReading;

class SettingsSectionTitle extends StatelessWidget {
  const SettingsSectionTitle(this.title, {super.key});

  final String title;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.only(bottom: WsMetrics.space3),
    child: Text(
      title,
      style: smallStyle(context.ws.textMuted, WsMetrics.fwMedium),
    ),
  );
}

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
        borderRadius: BorderRadius.circular(WsMetrics.radius),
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

class _Button extends StatelessWidget {
  const _Button({
    required this.label,
    required this.onPressed,
    required this.foreground,
    this.background,
    this.icon,
    this.shortcut,
    this.focusNode,
    this.semanticsLabel,
    this.disabledReason,
    this.weight = WsMetrics.fwMedium,
    this.focusable = false,
  }) : assert(
         onPressed != null || disabledReason != null,
         'A disabled button says why',
       );

  final String label;
  final String? shortcut;

  final String? semanticsLabel;

  final VoidCallback? onPressed;
  final Color foreground;
  final Color? background;
  final FontWeight weight;

  final IconData? icon;

  final FocusNode? focusNode;
  final bool focusable;

  final String? disabledReason;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final enabled = onPressed != null;
    final color = enabled ? foreground : ws.textDisabled;
    final button = Semantics(
      button: true,
      enabled: enabled,
      label: semanticsLabel,
      child: _Pressable(
        onTap: onPressed,
        focusNode: focusNode,
        canRequestFocus: focusable || focusNode != null,
        shape: const StadiumBorder(),
        fill: background == null || enabled ? background : ws.hoverCard,
        child: Container(
          height: WsMetrics.sizeButton,
          padding: const EdgeInsets.symmetric(horizontal: buttonPadding),
          child: Row(
            mainAxisSize: MainAxisSize.min,
            mainAxisAlignment: MainAxisAlignment.center,
            children: [
              if (icon case final icon?) ...[
                Icon(icon, size: WsMetrics.iconMd, color: color),
                const SizedBox(width: WsMetrics.space2),
              ],
              Flexible(
                child: ExcludeSemantics(
                  excluding: semanticsLabel != null,
                  child: Text(
                    label,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: _buttonLabel.copyWith(
                      color: color,
                      fontWeight: weight,
                    ),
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

class _Pressable extends StatefulWidget {
  const _Pressable({
    required this.onTap,
    required this.shape,
    required this.child,
    this.fill,
    this.focusNode,
    this.canRequestFocus = true,
  });

  final VoidCallback? onTap;
  final ShapeBorder shape;
  final Color? fill;
  final FocusNode? focusNode;
  final bool canRequestFocus;
  final Widget child;

  @override
  State<_Pressable> createState() => _PressableState();
}

class _PressableState extends State<_Pressable> {
  var _hovered = false;
  var _focused = false;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final enabled = widget.onTap != null;
    return Material(
      type: MaterialType.transparency,
      child: InkWell(
        onTap: widget.onTap,
        focusNode: widget.focusNode,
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

List<BoxShadow> focusRing(WsPalette ws) => [
  BoxShadow(color: ws.focus, spreadRadius: 2 * WsMetrics.focusWidth),
  BoxShadow(color: ws.card, spreadRadius: WsMetrics.focusWidth),
];

class ChromeButton extends StatefulWidget {
  const ChromeButton({
    super.key,
    required this.label,
    required this.onPressed,
    required this.builder,
    this.tooltip,
    this.selected,
    this.expanded,
    this.cursor = SystemMouseCursors.click,
  });

  final String label;
  final String? tooltip;
  final VoidCallback onPressed;
  final bool? selected;
  final bool? expanded;
  final MouseCursor cursor;
  final Widget Function(BuildContext context, bool hovered, bool focused)
  builder;

  @override
  State<ChromeButton> createState() => _ChromeButtonState();
}

class _ChromeButtonState extends State<ChromeButton> {
  var _hovered = false;
  var _focused = false;

  @override
  Widget build(BuildContext context) {
    final button = Semantics(
      button: true,
      selected: widget.selected,
      expanded: widget.expanded,
      label: widget.label,
      onTap: widget.onPressed,
      child: ExcludeSemantics(
        child: FocusableActionDetector(
          mouseCursor: widget.cursor,
          onShowHoverHighlight: (hovered) => setState(() => _hovered = hovered),
          onShowFocusHighlight: (focused) => setState(() => _focused = focused),
          actions: {
            ActivateIntent: CallbackAction<ActivateIntent>(
              onInvoke: (_) => widget.onPressed(),
            ),
          },
          child: GestureDetector(
            behavior: HitTestBehavior.opaque,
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

class FocusRing extends StatelessWidget {
  const FocusRing({
    super.key,
    required this.shown,
    required this.shape,
    required this.child,
  });

  final bool shown;
  final ShapeBorder shape;
  final Widget child;

  @override
  Widget build(BuildContext context) => CustomPaint(
    painter: shown ? _FocusRingPainter(shape, context.ws.focus) : null,
    child: child,
  );
}

class _FocusRingPainter extends CustomPainter {
  const _FocusRingPainter(this.shape, this.color);

  final ShapeBorder shape;
  final Color color;

  static const _centre = WsMetrics.focusWidth * 1.5;

  @override
  void paint(Canvas canvas, Size size) {
    canvas.drawPath(
      shape.getOuterPath((Offset.zero & size).inflate(_centre)),
      Paint()
        ..color = color
        ..style = PaintingStyle.stroke
        ..strokeWidth = WsMetrics.focusWidth,
    );
  }

  @override
  bool shouldRepaint(_FocusRingPainter old) =>
      old.shape != shape || old.color != color;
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

const _buttonLabel = TextStyle(fontSize: WsMetrics.fsCompact);
const buttonPadding = 10.0;

class PrimaryButton extends StatelessWidget {
  const PrimaryButton({
    super.key,
    required this.label,
    required this.onPressed,
    this.shortcut,
    this.focusNode,
    this.semanticsLabel,
    this.disabledReason,
    this.focusable = false,
  });

  final String label;
  final String? shortcut;

  final VoidCallback? onPressed;
  final FocusNode? focusNode;
  final String? semanticsLabel;
  final String? disabledReason;
  final bool focusable;

  @override
  Widget build(BuildContext context) => _Button(
    label: label,
    shortcut: shortcut,
    onPressed: onPressed,
    focusNode: focusNode,
    focusable: focusable,
    semanticsLabel: semanticsLabel,
    disabledReason: disabledReason,
    foreground: context.ws.onKey,
    background: context.ws.key,
    weight: WsMetrics.fwSemibold,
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
    this.onConfirm,
  });

  final String title;
  final List<Widget> children;
  final String? action;
  final VoidCallback? onConfirm;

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
          onPressed: () {
            onConfirm?.call();
            Navigator.of(context).pop(true);
          },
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
          backgroundColor: Colors.transparent,
          elevation: 0,
          child: FloatingPanel(
            constraints: const BoxConstraints(maxWidth: 520),
            padding: const EdgeInsets.all(WsMetrics.space5),
            child: Material(
              type: MaterialType.transparency,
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
    this.actions = const [],
  });

  final String text;

  final bool danger;

  final bool info;

  final List<Widget> actions;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final shown = SelectableText(
      text,
      style: TextStyle(
        color: info
            ? ws.textMuted
            : danger
            ? ws.danger
            : ws.warning,
        fontSize: WsMetrics.fsCompact,
      ),
    );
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
        borderRadius: BorderRadius.circular(WsMetrics.radius),
      ),
      child: actions.isEmpty
          ? shown
          : Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              spacing: WsMetrics.space2,
              children: [
                shown,
                Wrap(
                  spacing: WsMetrics.space2,
                  runSpacing: WsMetrics.space2,
                  crossAxisAlignment: WrapCrossAlignment.center,
                  children: actions,
                ),
              ],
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
    this.focusable = false,
  });

  final String label;
  final IconData? icon;
  final String? shortcut;
  final Color? color;
  final VoidCallback? onPressed;
  final FocusNode? focusNode;
  final String? semanticsLabel;
  final String? disabledReason;
  final bool focusable;

  @override
  Widget build(BuildContext context) => _Button(
    label: label,
    icon: icon,
    shortcut: shortcut,
    onPressed: onPressed,
    focusNode: focusNode,
    focusable: focusable,
    semanticsLabel: semanticsLabel,
    disabledReason: disabledReason,
    foreground: color ?? context.ws.textMuted,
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
    this.focusable = false,
  });

  final String label;
  final IconData? icon;
  final String? shortcut;
  final VoidCallback onPressed;
  final FocusNode? focusNode;
  final bool on;
  final bool focusable;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return _Button(
      label: label,
      icon: icon,
      shortcut: shortcut,
      onPressed: onPressed,
      focusNode: focusNode,
      focusable: focusable,
      foreground: on ? ws.accent : ws.textMuted,
      background: on ? ws.accentSubtle : null,
    );
  }
}

class FloatingPanel extends StatelessWidget {
  const FloatingPanel({
    super.key,
    this.width,
    this.constraints,
    this.padding,
    this.rim = GlassRim.neutral,
    required this.child,
  });

  final double? width;
  final BoxConstraints? constraints;
  final EdgeInsetsGeometry? padding;
  final GlassRim rim;
  final Widget child;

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

class LiquidIconButton extends StatelessWidget {
  const LiquidIconButton({
    super.key,
    required this.icon,
    required this.tooltip,
    required this.onPressed,
    this.semanticsLabel,
    this.caption,
    this.mark,
    this.on = false,
    this.spinning = false,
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
  final IconData? mark;
  final bool on;
  final bool spinning;
  final String? disabledReason;
  final FocusNode? focusNode;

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
          : ws.textMuted,
    );
    final button = Semantics(
      button: true,
      enabled: enabled,
      selected: on,
      label: semanticsLabel ?? tooltip,
      child: _Pressable(
        onTap: onPressed,
        focusNode: focusNode,
        shape: const CircleBorder(),
        fill: on && enabled ? ws.accentSubtle : null,
        child: SizedBox.square(
          dimension: WsMetrics.sizeButton,
          child: Stack(
            alignment: Alignment.center,
            children: [
              spinning ? _Spin(child: glyph) : glyph,
              if (mark case final mark?)
                Positioned(
                  right: 0,
                  top: 0,
                  child: Icon(
                    mark,
                    size: WsMetrics.fsCaption,
                    color: ws.warning,
                  ),
                ),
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

class _Spin extends StatefulWidget {
  const _Spin({required this.child});

  final Widget child;

  @override
  State<_Spin> createState() => _SpinState();
}

class _SpinState extends State<_Spin> with SingleTickerProviderStateMixin {
  late final _turns = AnimationController(
    vsync: this,
    duration: const Duration(seconds: 1),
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
  void dispose() {
    _turns.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) =>
      RotationTransition(turns: _turns, child: widget.child);
}

class InputCard extends StatelessWidget {
  const InputCard({
    super.key,
    this.ring,
    this.rim = GlassRim.neutral,
    this.composer = false,
    required this.padding,
    required this.child,
  });

  final Color? ring;
  final GlassRim rim;
  final bool composer;
  final EdgeInsetsGeometry padding;
  final Widget child;

  @override
  Widget build(BuildContext context) => DecoratedBox(
    decoration: BoxDecoration(
      borderRadius: BorderRadius.circular(WsMetrics.radius),
      boxShadow: [
        if (ring case final ring?) BoxShadow(color: ring, spreadRadius: 1),
      ],
    ),
    child: Glass(
      rim: rim,
      composer: composer,
      child: Padding(
        padding: padding,
        child: Material(type: MaterialType.transparency, child: child),
      ),
    ),
  );
}

class SendButton extends StatelessWidget {
  const SendButton({
    super.key,
    required this.label,
    required this.onPressed,
    this.icon = LucideIcons.arrowUp,
    this.tooltip,
    this.busy = false,
    this.shortcut,
    this.disabledReason,
  }) : assert(
         onPressed != null || disabledReason != null,
         'A disabled button says why',
       );

  final String label;
  final IconData icon;
  final String? tooltip;
  final bool busy;
  final VoidCallback? onPressed;
  final String? shortcut;
  final String? disabledReason;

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

class StopButton extends StatelessWidget {
  const StopButton({super.key, required this.onPressed, this.shortcut = ''});

  final VoidCallback? onPressed;
  final String shortcut;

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
            borderRadius: BorderRadius.circular(2),
          ),
        ),
      ),
    );
  }
}

class _RoundButton extends StatelessWidget {
  const _RoundButton({
    required this.label,
    required this.tooltip,
    required this.fill,
    required this.onPressed,
    required this.child,
  });

  final String label;
  final String tooltip;
  final Color fill;
  final VoidCallback? onPressed;
  final Widget child;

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
    this.wrap = false,
  });

  final List<(T, String)> options;
  final T selected;
  final ValueChanged<T> onSelect;

  final bool dense;

  final bool wrap;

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
      padding: const EdgeInsets.all(2),
      decoration: BoxDecoration(
        color: ws.subtle,
        border: Border.all(color: ws.borderStrong),
        borderRadius: BorderRadius.circular(WsMetrics.radius),
      ),
      child: Material(
        type: MaterialType.transparency,
        child: wrap
            ? Wrap(children: segments)
            : Row(mainAxisSize: MainAxisSize.min, children: segments),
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
          borderRadius: BorderRadius.circular(WsMetrics.radius),
          child: Ink(
            height: dense ? 20 : 24,
            padding: EdgeInsets.symmetric(
              horizontal: dense ? WsMetrics.space2 : WsMetrics.space4,
            ),
            decoration: selected
                ? BoxDecoration(
                    color: ws.accentSubtle,
                    borderRadius: BorderRadius.circular(WsMetrics.radius),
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

class ChipRow<T> extends StatelessWidget {
  const ChipRow({
    super.key,
    required this.items,
    required this.label,
    required this.removeTooltip,
    required this.onRemove,
    this.onTap,
    this.maxWidth = 240,
  });

  final List<T> items;
  final String Function(T item) label;
  final String removeTooltip;
  final ValueChanged<T> onRemove;
  final ValueChanged<T>? onTap;
  final double maxWidth;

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
              padding: const EdgeInsets.only(
                left: WsMetrics.space3,
                right: WsMetrics.space1,
              ),
              decoration: BoxDecoration(
                border: Border.all(color: ws.rimChip),
                borderRadius: BorderRadius.circular(WsMetrics.radius),
              ),
              child: Row(
                mainAxisSize: MainAxisSize.min,
                spacing: WsMetrics.space2,
                children: [
                  Flexible(
                    child: GestureDetector(
                      onTap: onTap == null ? null : () => onTap!(item),
                      child: Text(
                        label(item),
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: TextStyle(
                          fontSize: WsMetrics.fsCompact,
                          color: ws.text,
                        ),
                      ),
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

class LoadedDialog<T, R> extends StatefulWidget {
  const LoadedDialog({
    super.key,
    required this.title,
    required this.load,
    required this.builder,
    this.onError,
    this.settle,
  });

  final String title;
  final Future<T> load;
  final Widget Function(BuildContext context, T loaded) builder;
  final void Function(Object error)? onError;
  final R? Function(T loaded)? settle;

  @override
  State<LoadedDialog<T, R>> createState() => _LoadedDialogState<T, R>();
}

class _LoadedDialogState<T, R> extends State<LoadedDialog<T, R>> {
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
      final done = snapshot.connectionState == ConnectionState.done;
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
