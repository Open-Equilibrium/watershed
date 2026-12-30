import 'package:flutter/material.dart';

import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'explorer.dart' show untitled;

class const BlockTitleField({
  super.key,
  required final TextEditingController controller,
  required final FocusNode focusNode,
  final bool? selectAllOnFocus,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Semantics(
      label: 'Title',
      child: TextField(
        controller: controller,
        focusNode: focusNode,
        selectAllOnFocus: selectAllOnFocus,
        style: TextStyle(
          fontSize: WsMetrics.fsProse,
          fontWeight: WsMetrics.fwSemibold,
          color: ws.text,
        ),
        decoration: .collapsed(
          hintText: untitled,
          hintStyle: TextStyle(color: ws.textFaint),
        ),
      ),
    );
  }
}
