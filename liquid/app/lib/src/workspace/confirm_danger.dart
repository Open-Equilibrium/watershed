import 'package:flutter/material.dart';

import '../after_build.dart';
import '../controls.dart';
import '../owned_subtree.dart';

Future<bool> confirmDanger(
  BuildContext context, {
  required String title,
  required String action,
  String? text,
}) async =>
    await showDialog<bool>(
      context: context,
      builder: (context) => DangerDialog(
        title: title,
        action: action,
        children: [
          if (text != null) Text(text, style: DangerDialog.text(context)),
        ],
      ),
    ) ??
    false;

Future<bool> confirmLoss(
  BuildContext context, {
  required String title,
  required String action,
  required String text,
}) async =>
    await showDialog<bool>(
      context: context,
      builder: (_) => _Loss(title, action, text),
    ) ??
    false;

class const _Loss(final String title, final String action, final String text)
    extends StatefulWidget {
  @override
  State<_Loss> createState() => _LossState();
}

class _LossState() extends State<_Loss> {
  final _cancel = FocusNode(debugLabel: 'Cancel a loss');

  @override
  void initState() {
    super.initState();
    afterBuild(_cancel.requestFocus);
  }

  @override
  void dispose() {
    _cancel.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => FocusableButtons(
    child: ActionDialog(
      title: widget.title,
      cancelled: false,
      dismissFocus: _cancel,
      actions: [
        DangerButton(
          label: widget.action,
          onPressed: () => Navigator.of(context).pop(true),
        ),
      ],
      children: [Text(widget.text, style: DangerDialog.text(context))],
    ),
  );
}

Future<bool> confirmAction(
  BuildContext context, {
  required String title,
  required String action,
  String? text,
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
          if (text != null) Text(text, style: DangerDialog.text(context)),
        ],
      ),
    ) ??
    false;
