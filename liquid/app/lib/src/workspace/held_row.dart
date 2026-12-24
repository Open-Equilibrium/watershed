import 'package:flutter/material.dart';

import '../controls.dart';
import '../format.dart' show dayAndClock;
import '../owned_subtree.dart';
import '../rust/api/database.dart';
import '../rust/api/local_model.dart';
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
      final leftOut = {for (final out in held.leftOut) out.field};
      final texts = [
        for (final cell in held.cells)
          if (!leftOut.contains(cell.field))
            if (database.fields.byId(cell.field) case final field?)
              if (textOf(field, cell.value) case final text
                  when text.isNotEmpty)
                (field.name, text),
      ];
      Widget listed(Iterable<(String, String)> texts) => Container(
        constraints: const BoxConstraints(maxHeight: 240),
        padding: const .all(WsMetrics.space4),
        decoration: roundedBox(ws.subtle, border: ws.border),
        child: SingleChildScrollView(
          child: SelectableText(
            [for (final (name, text) in texts) '$name: $text'].join('\n'),
            style: compactStyle(ws.text),
          ),
        ),
      );
      void pick(bool letThrough) => Navigator.of(context).pop(letThrough);
      return ActionDialog(
        title: !held.readable
            ? 'Held back: this text cannot be shown'
            : held.checked
            ? 'Held back: this text looks suspicious'
            : held.harmless
            ? 'Held back: not every value fits'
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
                : held.harmless
                ? 'Its text looks harmless.'
                : 'Nobody has looked at it yet. It comes from outside.',
            style: DangerDialog.text(context),
          ),
          if (texts.isNotEmpty) listed(texts),
          if (held.leftOut.isNotEmpty) ...[
            Text(
              'These values no longer fit the row. They are left out when you '
              'let it through:',
              style: DangerDialog.text(context),
            ),
            listed([for (final out in held.leftOut) (out.name, out.text)]),
          ],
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
          letThrough ? .setOutsideRow : .removeRow,
          block: table,
          row: held.row,
          on: letThrough,
          values: [
            if (letThrough)
              for (final out in held.leftOut) out.field,
          ],
        ),
      )
      .then<void>((_) {}, onError: (Object _) {});
}
