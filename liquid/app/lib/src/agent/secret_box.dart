import 'package:flutter/material.dart';

import '../pasted_keys/name_text.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

class SecretInput() extends ChangeNotifier {
  this {
    controller.addListener(notifyListeners);
  }

  final controller = TextEditingController();
  final focus = FocusNode();

  bool get empty => controller.text.trim().isEmpty;

  void forget() => controller.clear();

  @override
  void dispose() {
    forget();
    controller.dispose();
    focus.dispose();
    super.dispose();
  }
}

class const SecretBox(
  final SecretInput input, {
  super.key,
  required final String label,
  final String? hint,
  final String? prefix,
  final bool secret = true,
  final bool named = false,
  final bool shown = false,
  final bool autofocus = false,
  final Widget? trailing,
  final ValueChanged<String>? onChanged,
  final ValueChanged<String>? onSubmitted,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final style = uiStyle(ws.text);
    final decoration = InputDecoration(
      isCollapsed: true,
      border: .none,
      hintText: hint,
      hintStyle: uiStyle(ws.textPlaceholder),
    );
    return Container(
      height: WsMetrics.sizeButton,
      decoration: roundedBox(ws.card, border: ws.borderStrong),
      child: Row(
        children: [
          if (prefix case final prefix?)
            Container(
              padding: const .symmetric(horizontal: WsMetrics.space3),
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
              padding: .symmetric(
                horizontal: prefix == null
                    ? WsMetrics.space3
                    : WsMetrics.space2,
              ),
              child: Semantics(
                label: label,
                child: named && !secret
                    ? NameText(
                        controller: input.controller,
                        focusNode: input.focus,
                        autofocus: autofocus,
                        style: style,
                        decoration: decoration,
                        onChanged: onChanged,
                        onSubmitted: onSubmitted,
                      )
                    : TextField(
                        controller: input.controller,
                        focusNode: input.focus,
                        autofocus: autofocus,
                        obscureText: secret && !shown,
                        enableSuggestions: !secret,
                        autocorrect: false,
                        textInputAction: .done,
                        style: style,
                        decoration: decoration,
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
