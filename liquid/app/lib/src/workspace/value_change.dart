import 'package:flutter/material.dart';

import '../diff/change_look.dart';
import '../theme/text_figures.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

List<InlineSpan> valueChange(
  WsPalette ws,
  String before,
  String after, {
  String between = ' → ',
}) => [
  if (before.isNotEmpty) changedSpan(changeLook(ws, .removed), before),
  if (before.isNotEmpty && after.isNotEmpty) TextSpan(text: between),
  if (after.isNotEmpty) changedSpan(changeLook(ws, .added), after),
];

class const ValueChange({
  super.key,
  final String name = '',
  required final String before,
  required final String after,
  final String between = ' → ',
  final TextStyle? style,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Text.rich(
      TextSpan(
        children: [
          if (name.isNotEmpty) TextSpan(text: '$name '),
          ...valueChange(ws, before, after, between: between),
        ],
      ),
      style: style ?? uiStyle(ws.text).tabular,
    );
  }
}
