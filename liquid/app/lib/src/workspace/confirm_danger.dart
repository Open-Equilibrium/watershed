import 'package:flutter/material.dart';

import '../controls.dart';

Future<bool> confirmDanger(
  BuildContext context, {
  required String title,
  required String action,
  required String text,
}) async =>
    await showDialog<bool>(
      context: context,
      builder: (context) => DangerDialog(
        title: title,
        action: action,
        children: [Text(text, style: DangerDialog.text(context))],
      ),
    ) ??
    false;
