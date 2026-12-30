import 'package:flutter/material.dart';

import '../diff/change_look.dart';
import '../theme/text_figures.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

List<InlineSpan> _valueChange(WsPalette ws, String before, String after) => [
  if (before.isNotEmpty) changedSpan(changeLook(ws, .removed), before),
  if (before.isNotEmpty && after.isNotEmpty) const TextSpan(text: ' → '),
  if (after.isNotEmpty) changedSpan(changeLook(ws, .added), after),
];

class const ValueChange({
  super.key,
  final String name = '',
  required final String before,
  required final String after,
  final TextStyle? style,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Text.rich(
      TextSpan(
        children: [
          if (name.isNotEmpty) TextSpan(text: '$name '),
          ..._valueChange(ws, before, after),
        ],
      ),
      style: style ?? uiStyle(ws.text).tabular,
    );
  }
}
