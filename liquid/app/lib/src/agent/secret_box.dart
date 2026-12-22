import 'package:flutter/material.dart';

import '../theme/theme.dart';
import '../theme/tokens.g.dart';

class SecretInput {
  final controller = TextEditingController();
  final focus = FocusNode();

  bool get empty => controller.text.trim().isEmpty;

  void forget() => controller.clear();

  void dispose() {
    forget();
    controller.dispose();
    focus.dispose();
  }
}

class SecretBox extends StatelessWidget {
  const SecretBox(
    this.input, {
    super.key,
    required this.label,
    this.hint,
    this.prefix,
    this.secret = true,
    this.shown = false,
    this.trailing,
    this.onChanged,
    this.onSubmitted,
  });

  final SecretInput input;
  final String label;
  final String? hint;
  final String? prefix;
  final bool secret;
  final bool shown;
  final Widget? trailing;
  final ValueChanged<String>? onChanged;
  final ValueChanged<String>? onSubmitted;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Container(
      height: WsMetrics.sizeButton,
      decoration: roundedBox(ws.card, border: ws.borderStrong),
      child: Row(
        children: [
          if (prefix case final prefix?)
            Container(
              padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space3),
              decoration: BoxDecoration(
                border: Border(right: BorderSide(color: ws.border)),
              ),
              child: Text(
                prefix,
                style: monoStyle(context, color: ws.textMuted),
              ),
            ),
          Expanded(
            child: Padding(
              padding: EdgeInsets.symmetric(
                horizontal: prefix == null
                    ? WsMetrics.space3
                    : WsMetrics.space2,
              ),
              child: Semantics(
                label: label,
                child: TextField(
                  controller: input.controller,
                  focusNode: input.focus,
                  obscureText: secret && !shown,
                  enableSuggestions: !secret,
                  autocorrect: false,
                  textInputAction: TextInputAction.done,
                  style: uiStyle(ws.text),
                  decoration: InputDecoration(
                    isCollapsed: true,
                    border: InputBorder.none,
                    hintText: hint,
                    hintStyle: uiStyle(ws.textPlaceholder),
                  ),
                  onChanged: onChanged,
                  onSubmitted: onSubmitted,
                ),
              ),
            ),
          ),
          ?trailing,
        ],
      ),
    );
  }
}
