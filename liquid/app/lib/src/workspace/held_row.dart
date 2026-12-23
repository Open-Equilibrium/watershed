import 'package:flutter/material.dart';

import '../controls.dart';
import '../format.dart' show dayAndClock;
import '../owned_subtree.dart';
import '../rust/api/database.dart';
import '../rust/api/local_model.dart';
import '../rust/api/workspace.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'lookup.dart';
import 'table_cells.dart';
import 'workspace_state.dart';

class const HeldTitle({
  super.key,
  required final String title,
  required final VoidCallback onOpen,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Row(
      spacing: WsMetrics.space2,
      children: [
        if (title.isNotEmpty) Flexible(child: cellText(title)),
        Semantics(
          button: true,
          child: InkWell(
            borderRadius: .circular(WsMetrics.radius),
            onTap: onOpen,
            child: Container(
              height: 22,
              padding: const .symmetric(horizontal: WsMetrics.space2),
              decoration: roundedBox(ws.warningSubtle),
              child: Row(
                mainAxisSize: .min,
                spacing: WsMetrics.space1,
                children: [
                  Icon(LucideIcons.lock, size: 12, color: ws.warning),
                  Text('Held back', style: smallStyle(ws.warning)),
                ],
              ),
            ),
          ),
        ),
      ],
    );
  }
}

Future<void> showHeldRow(
  BuildContext context, {
  required WorkspaceState state,
  required String table,
  required BridgeHeldRow held,
  required BridgeDatabase database,
  required String Function(BridgeField field, BridgeCell cell) textOf,
}) async {
  final letThrough = await showOwnedDialog<bool>(
    context: context,
    builder: (context) {
      final ws = context.ws;
      final texts = [
        for (final cell in held.cells)
          if (database.fields.byId(cell.field) case final field?)
            if (textOf(field, cell.value) case final text when text.isNotEmpty)
              (field.name, text),
      ];
      void pick(bool letThrough) => Navigator.of(context).pop(letThrough);
      return ActionDialog(
        title: !held.readable
            ? 'Held back: this text cannot be shown'
            : held.checked
            ? 'Held back: this text looks suspicious'
            : 'Held back: this text is not checked yet',
        dismiss: 'Close',
        actions: [
          if (held.readable)
            SecondaryButton(
              label: 'Let it through',
              onPressed: () => pick(true),
            ),
          SecondaryButton(label: 'Delete', onPressed: () => pick(false)),
        ],
        children: [
          Text(
            !held.readable
                ? 'It needs a newer version of Liquid.'
                : held.checked
                ? 'It may give orders to an AI, or ask for passwords or '
                      'money. It can also be harmless.'
                : 'Nobody has looked at it yet. It comes from outside.',
            style: DangerDialog.text(context),
          ),
          if (held.readable)
            Container(
              constraints: const BoxConstraints(maxHeight: 240),
              padding: const .all(WsMetrics.space4),
              decoration: roundedBox(ws.subtle, border: ws.border),
              child: SingleChildScrollView(
                child: SelectableText(
                  [for (final (name, text) in texts) '$name: $text'].join('\n'),
                  style: compactStyle(ws.text),
                ),
              ),
            ),
          Text(
            'From outside, ${dayAndClock(.fromMillisecondsSinceEpoch(held.at))}. No Automation and no '
            'agent has used this row.',
            style: DangerDialog.text(context),
          ),
        ],
      );
    },
  );
  if (letThrough == null) return;
  await state
      .apply(
        mutation(
          letThrough
              ? BridgeMutationKind.setOutsideRow
              : BridgeMutationKind.removeRow,
          block: table,
          row: held.row,
          on: letThrough,
        ),
      )
      .then<void>((_) {}, onError: (Object _) {});
}
