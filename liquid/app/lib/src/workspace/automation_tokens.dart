import 'package:flutter/material.dart';

import '../addressed_text.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../menu.dart' show touchTarget;
import 'choice_anchor.dart';
import 'table_view_parts.dart' show touchFirst;

double get tokenHeight => touchFirst ? touchTarget : 30;

class const Token({
  super.key,
  required final String name,
  required final String label,
  required final List<Choice> choices,
  final List<String> means = const [],
  final bool reference = false,
  final bool danger = false,
  final bool add = false,
  final IconData? icon,
}) extends StatelessWidget {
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
      menu: choosing(choices, again: false, means: means),
      height:
          WsMetrics.rowMenu * (choices.length + means.length) +
          2 * WsMetrics.space2,
      anchor: (toggle, _) => Semantics(
        button: true,
        child: InkWell(
          key: Key('token $name'),
          borderRadius: .circular(WsMetrics.radius),
          onTap: choices.isEmpty ? null : toggle,
          child: Container(
            height: tokenHeight,
            padding: const .symmetric(horizontal: WsMetrics.space4),
            decoration: roundedBox(fill, border: border),
            child: Row(
              mainAxisSize: .min,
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
                  child: AddressedText(
                    label,
                    maxLines: 1,
                    overflow: .ellipsis,
                    style: TextStyle(
                      fontSize: WsMetrics.fsUi,
                      color: color,
                      fontWeight: reference ? WsMetrics.fwMedium : null,
                      decoration: danger ? .lineThrough : null,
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

class const TokenField({
  super.key,
  required final TextEditingController controller,
  required final String hint,
  required final ValueChanged<bool> onFocus,
  required final ValueChanged<String> onSubmitted,
  required final double width,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Container(
      width: width,
      height: tokenHeight,
      padding: const .symmetric(horizontal: WsMetrics.space3),
      alignment: .centerLeft,
      decoration: roundedBox(ws.subtle, border: ws.border),
      child: Focus(
        onFocusChange: onFocus,
        child: TextField(
          controller: controller,
          onSubmitted: onSubmitted,
          style: uiStyle(ws.text),
          decoration: .collapsed(
            hintText: hint,
            hintStyle: TextStyle(color: ws.textFaint),
          ),
        ),
      ),
    );
  }
}
