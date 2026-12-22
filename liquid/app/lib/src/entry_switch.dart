import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'controls.dart';
import 'theme/theme.dart';
import 'theme/tokens.g.dart';

class SwitchMark extends StatelessWidget {
  const SwitchMark({super.key, required this.on});

  final bool on;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Container(
      width: 30,
      height: 18,
      padding: const EdgeInsets.all(3),
      alignment: on
          ? AlignmentDirectional.centerEnd
          : AlignmentDirectional.centerStart,
      decoration: ShapeDecoration(
        color: on ? ws.accent : ws.borderStrong,
        shape: const StadiumBorder(),
      ),
      child: Container(
        width: 12,
        height: 12,
        decoration: BoxDecoration(color: ws.surface, shape: BoxShape.circle),
      ),
    );
  }
}

class EntryLine extends StatelessWidget {
  const EntryLine({
    super.key,
    this.icon,
    required this.name,
    this.title,
    this.trailing,
    this.indented = false,
    this.inset = 0,
  });

  final IconData? icon;
  final String name;
  final Widget? title;
  final Widget? trailing;
  final bool indented;
  final double inset;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Container(
      constraints: const BoxConstraints(minHeight: WsMetrics.rowMenu),
      padding: EdgeInsetsDirectional.only(
        start: inset + (indented ? WsMetrics.space5 : 0),
        end: inset,
      ),
      child: Row(
        spacing: 10,
        children: [
          if (icon case final icon?)
            Icon(icon, size: WsMetrics.iconMd, color: ws.textMuted),
          Expanded(child: title ?? Text(name, style: uiStyle(ws.text))),
          ?trailing,
        ],
      ),
    );
  }
}

class EntrySwitch extends StatefulWidget {
  const EntrySwitch({
    super.key,
    this.icon,
    required this.name,
    this.title,
    required this.label,
    required this.on,
    required this.onChanged,
    this.note,
    this.focusNode,
    this.indented = false,
    this.inset = 0,
    this.markOnly = false,
  });

  final IconData? icon;
  final String name;
  final Widget? title;
  final String label;
  final bool on;
  final ValueChanged<bool>? onChanged;
  final String? note;
  final FocusNode? focusNode;
  final bool indented;
  final double inset;
  final bool markOnly;

  @override
  State<EntrySwitch> createState() => _EntrySwitchState();
}

class _EntrySwitchState extends State<EntrySwitch> {
  var _focused = false;
  var _hovered = false;

  void _flip() => widget.onChanged?.call(!widget.on);

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final round = BorderRadius.circular(WsMetrics.radius);
    final floating = widget.inset > 0;
    final enabled = widget.onChanged != null;
    final mark = Opacity(
      opacity: enabled ? 1 : 0.45,
      child: SwitchMark(on: widget.on),
    );
    final lit = enabled && floating && (_hovered || _focused);
    return Semantics(
      container: true,
      enabled: enabled,
      focusable: enabled,
      focused: enabled ? _focused : null,
      toggled: widget.on,
      label: widget.label,
      hint: widget.note,
      onTap: enabled ? _flip : null,
      child: ExcludeSemantics(
        child: FocusableActionDetector(
          enabled: enabled,
          focusNode: widget.focusNode,
          mouseCursor: enabled ? SystemMouseCursors.click : MouseCursor.defer,
          onShowHoverHighlight: (hovered) => setState(() => _hovered = hovered),
          onFocusChange: (focused) => setState(() => _focused = focused),
          shortcuts: const {
            SingleActivator(LogicalKeyboardKey.space): ActivateIntent(),
            SingleActivator(LogicalKeyboardKey.enter): ActivateIntent(),
          },
          actions: {
            ActivateIntent: CallbackAction<ActivateIntent>(
              onInvoke: (_) => _flip(),
            ),
          },
          child: GestureDetector(
            behavior: HitTestBehavior.opaque,
            onTap: enabled ? _flip : null,
            child: FocusRing(
              shown: _focused && !floating,
              shape: RoundedRectangleBorder(borderRadius: round),
              child: DecoratedBox(
                decoration: BoxDecoration(
                  color: lit ? ws.glassHighlight : null,
                  border: Border.all(
                    color: lit ? ws.glassHighlightRim : Colors.transparent,
                  ),
                  borderRadius: round,
                ),
                child: widget.markOnly
                    ? mark
                    : EntryLine(
                        icon: widget.icon,
                        name: widget.name,
                        title: widget.title,
                        indented: widget.indented,
                        inset: widget.inset,
                        trailing: Row(
                          mainAxisSize: MainAxisSize.min,
                          spacing: 10,
                          children: [
                            if (widget.note case final note?)
                              Text(note, style: smallStyle(ws.textFaint)),
                            mark,
                          ],
                        ),
                      ),
              ),
            ),
          ),
        ),
      ),
    );
  }
}
