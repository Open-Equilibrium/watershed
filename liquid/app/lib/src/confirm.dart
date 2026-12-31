import 'package:flutter/material.dart';

import 'controls.dart';
import 'owned_subtree.dart';

Future<bool> confirmAction(
  BuildContext context, {
  required String title,
  required String action,
  String? text,
  List<Widget> more = const [],
  String? refused,
  bool danger = false,
  bool cancelFirst = false,
}) async =>
    await showOwnedDialog<bool>(
      context: context,
      builder: (context) {
        final confirm = refused == null
            ? () => Navigator.of(context).pop(true)
            : null;
        return ActionDialog(
          title: title,
          cancelFirst: cancelFirst,
          actions: [
            danger
                ? DangerButton(
                    label: action,
                    onPressed: confirm,
                    disabledReason: refused,
                  )
                : PrimaryButton(
                    label: action,
                    onPressed: confirm,
                    disabledReason: refused,
                  ),
          ],
          children: [
            if (text != null) Text(text, style: DangerDialog.text(context)),
            ...more,
          ],
        );
      },
    ) ??
    false;

Future<bool> confirmDanger(
  BuildContext context, {
  required String title,
  required String action,
  String? text,
  List<Widget> more = const [],
  bool cancelFirst = false,
}) => confirmAction(
  context,
  title: title,
  action: action,
  text: text,
  more: more,
  danger: true,
  cancelFirst: cancelFirst,
);
