import 'package:flutter/material.dart';

import 'menu.dart';
import 'shortcuts/keymap.dart' show escapeKey;
import 'theme/icons.dart';
import 'theme/theme.dart';
import 'theme/tokens.g.dart';

Widget choiceDialog(
  BuildContext context, {
  required Key dialogKey,
  required ChoiceList choices,
  double maxHeight = double.infinity,
  String? empty,
  Widget? footer,
}) => CallbackShortcuts(
  bindings: {escapeKey: () => Navigator.of(context).pop()},
  child: Dialog(
    key: dialogKey,
    backgroundColor: context.ws.surface,
    shape: RoundedRectangleBorder(borderRadius: .circular(WsMetrics.radius)),
    child: ConstrainedBox(
      constraints: BoxConstraints(maxWidth: 360, maxHeight: maxHeight),
      child: Padding(
        padding: const .all(WsMetrics.space2),
        child: Column(
          mainAxisSize: .min,
          crossAxisAlignment: .stretch,
          children: [
            Flexible(child: choices),
            if (empty != null)
              Padding(
                padding: const .all(WsMetrics.space2),
                child: Text(empty, style: smallStyle(context.ws.textFaint)),
              ),
            ?footer,
          ],
        ),
      ),
    ),
  ),
);

Widget choiceSearch(
  BuildContext context, {
  required Key fieldKey,
  required String hint,
  required ValueChanged<String> onChanged,
  FocusNode? focus,
  TextEditingController? controller,
  bool icon = true,
}) => Padding(
  padding: const .only(bottom: WsMetrics.space2),
  child: TextField(
    key: fieldKey,
    controller: controller,
    focusNode: focus,
    autofocus: focus == null,
    onChanged: onChanged,
    style: const TextStyle(fontSize: WsMetrics.fsCompact),
    decoration: InputDecoration(
      isDense: true,
      hintText: hint,
      prefixIcon: icon
          ? Icon(
              LucideIcons.search,
              size: WsMetrics.iconSm,
              color: context.ws.textFaint,
            )
          : null,
      prefixIconConstraints: icon ? const BoxConstraints(minWidth: 28) : null,
      border: OutlineInputBorder(borderRadius: .circular(WsMetrics.radius)),
    ),
  ),
);
