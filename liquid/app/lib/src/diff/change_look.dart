import 'package:flutter/painting.dart';

import '../theme/tokens.g.dart';
import 'diff_model.dart';

class const ChangeLook({
  final Color? fill,
  final Color? strong,
  final String sign = '',
  final String name = '',
  final TextStyle? text,
});

ChangeLook changeLook(WsPalette ws, DiffKind kind) => switch (kind) {
  .added => ChangeLook(
    fill: ws.diffAdd,
    strong: ws.diffAddStrong,
    sign: '+',
    name: 'Added',
    text: TextStyle(
      color: ws.text,
      backgroundColor: ws.diffAddStrong,
      decoration: .underline,
      decorationColor: ws.success,
      decorationThickness: 1.5,
    ),
  ),
  .removed => ChangeLook(
    fill: ws.diffDel,
    strong: ws.diffDelStrong,
    sign: '−',
    name: 'Removed',
    text: TextStyle(
      color: ws.text,
      backgroundColor: ws.diffDelStrong,
      decoration: .lineThrough,
      decorationColor: ws.danger,
      decorationThickness: 1,
    ),
  ),
  .hunk || .context => const ChangeLook(),
};

TextStyle changedStyle(ChangeLook look, TextStyle style) => switch (look.text) {
  final changed? =>
    style
        .merge(changed)
        .copyWith(
          decoration: .combine([?style.decoration, ?changed.decoration]),
        ),
  null => style,
};

String? spokenChange(ChangeLook look, String text) =>
    look.text == null ? null : '${look.name.toLowerCase()}: $text';

TextSpan changedSpan(
  ChangeLook look,
  String text, [
  TextStyle style = const TextStyle(),
]) => TextSpan(
  text: text,
  semanticsLabel: spokenChange(look, text),
  style: changedStyle(look, style),
);
