import 'package:flutter/material.dart';

import '../menu.dart';
import '../pasted_keys/name_text.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

Widget menuField(
  WsPalette ws, {
  required Widget child,
  double height = WsMetrics.rowMenu,
  EdgeInsets padding = const .symmetric(horizontal: WsMetrics.space3),
  EdgeInsets? margin,
}) => Container(
  height: height,
  margin: margin,
  padding: padding,
  alignment: .centerLeft,
  decoration: roundedBox(
    ws.card,
    border: ws.focus,
    width: WsMetrics.focusWidth,
  ),
  child: child,
);

MenuWidget menuNameField(
  WsPalette ws,
  TextEditingController name,
  FocusNode focus,
) => MenuWidget(
  menuField(
    ws,
    margin: const .all(WsMetrics.space1),
    child: Semantics(
      label: 'Name',
      child: NameText(
        controller: name,
        focusNode: focus,
        selectAllOnFocus: false,
        style: uiStyle(ws.text),
        decoration: const .collapsed(hintText: null),
      ),
    ),
  ),
);
