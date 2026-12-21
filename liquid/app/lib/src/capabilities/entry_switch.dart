import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../controls.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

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
    required this.icon,
    required this.name,
    this.trailing,
    this.indented = false,
    this.inset = 0,
  });

  final IconData icon;
  final String name;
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
          Icon(icon, size: WsMetrics.iconMd, color: ws.textMuted),
          Expanded(
            child: Text(
              name,
              style: TextStyle(fontSize: WsMetrics.fsUi, color: ws.text),
            ),
          ),
          ?trailing,
        ],
      ),
    );
  }
}

class EntrySwitch extends StatefulWidget {
  const EntrySwitch({
    super.key,
    required this.icon,
    required this.name,
    required this.label,
    required this.on,
    required this.onChanged,
    this.focusNode,
    this.indented = false,
    this.inset = 0,
  });

  final IconData icon;
  final String name;
  final String label;
  final bool on;
  final ValueChanged<bool> onChanged;
  final FocusNode? focusNode;
  final bool indented;
  final double inset;

  @override
  State<EntrySwitch> createState() => _EntrySwitchState();
}

class _EntrySwitchState extends State<EntrySwitch> {
  var _focused = false;
  var _hovered = false;

  void _flip() => widget.onChanged(!widget.on);

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final round = BorderRadius.circular(WsMetrics.radius);
    final floating = widget.inset > 0;
    final lit = floating && (_hovered || _focused);
    return Semantics(
      container: true,
      toggled: widget.on,
      label: widget.label,
      onTap: _flip,
      child: ExcludeSemantics(
        child: FocusableActionDetector(
          focusNode: widget.focusNode,
          mouseCursor: SystemMouseCursors.click,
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
            onTap: _flip,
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
                child: EntryLine(
                  icon: widget.icon,
                  name: widget.name,
                  indented: widget.indented,
                  inset: widget.inset,
                  trailing: SwitchMark(on: widget.on),
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }
}
