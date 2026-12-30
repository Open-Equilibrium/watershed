import 'package:flutter/material.dart';

import '../controls.dart';
import '../owned_subtree.dart';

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

Future<bool> confirmAction(
  BuildContext context, {
  required String title,
  required String action,
  required String text,
  List<Widget> above = const [],
}) async =>
    await showOwnedDialog<bool>(
      context: context,
      builder: (context) => ActionDialog(
        title: title,
        actions: [
          PrimaryButton(
            label: action,
            onPressed: () => Navigator.of(context).pop(true),
          ),
        ],
        children: [
          ...above,
          Text(text, style: DangerDialog.text(context)),
        ],
      ),
    ) ??
    false;
