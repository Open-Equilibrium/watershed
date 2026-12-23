import 'package:flutter/material.dart';

import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'choice_anchor.dart';

class Token extends StatelessWidget {
  const Token({
    super.key,
    required this.name,
    required this.label,
    required this.choices,
    this.reference = false,
    this.danger = false,
    this.add = false,
    this.icon,
  });

  final String name;
  final String label;
  final List<Choice> choices;
  final bool reference;
  final bool danger;
  final bool add;
  final IconData? icon;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final (fill, color, border) = danger
        ? (ws.dangerSubtle, ws.danger, Colors.transparent)
        : reference
        ? (ws.accentSubtle, ws.accent, Colors.transparent)
        : add
        ? (Colors.transparent, ws.textFaint, ws.borderStrong)
        : (ws.subtle, ws.text, ws.border);
    return QueryAnchor(
      menu: choosing(choices, again: false),
      height: WsMetrics.rowMenu * choices.length + 2 * WsMetrics.space2,
      anchor: (toggle, _) => Semantics(
        button: true,
        child: InkWell(
          key: Key('token $name'),
          borderRadius: BorderRadius.circular(WsMetrics.radius),
          onTap: choices.isEmpty ? null : toggle,
          child: Container(
            height: 30,
            padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space4),
            decoration: roundedBox(fill, border: border),
            child: Row(
              mainAxisSize: MainAxisSize.min,
              children: [
                if (add) ...[
                  Icon(LucideIcons.plus, size: 14, color: color),
                  const SizedBox(width: WsMetrics.space1),
                ],
                if (icon case final icon?) ...[
                  Icon(icon, size: 14, color: color),
                  const SizedBox(width: WsMetrics.space2),
                ],
                Flexible(
                  child: Text(
                    label,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: TextStyle(
                      fontSize: WsMetrics.fsUi,
                      color: color,
                      fontWeight: reference ? WsMetrics.fwMedium : null,
                      decoration: danger ? TextDecoration.lineThrough : null,
                    ),
                  ),
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}

class TokenField extends StatelessWidget {
  const TokenField({
    super.key,
    required this.controller,
    required this.hint,
    required this.onFocus,
    required this.onSubmitted,
    required this.width,
  });

  final TextEditingController controller;
  final String hint;
  final ValueChanged<bool> onFocus;
  final ValueChanged<String> onSubmitted;
  final double width;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Container(
      width: width,
      height: 30,
      padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space3),
      alignment: Alignment.centerLeft,
      decoration: roundedBox(ws.subtle, border: ws.border),
      child: Focus(
        onFocusChange: onFocus,
        child: TextField(
          controller: controller,
          onSubmitted: onSubmitted,
          style: uiStyle(ws.text),
          decoration: InputDecoration.collapsed(
            hintText: hint,
            hintStyle: TextStyle(color: ws.textFaint),
          ),
        ),
      ),
    );
  }
}
