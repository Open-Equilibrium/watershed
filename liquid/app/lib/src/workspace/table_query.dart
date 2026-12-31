import 'package:flutter/material.dart';

import '../controls.dart';
import '../menu.dart';
import '../rust/api/database.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'field_panel.dart';
import 'field_rules.dart';
import 'lookup.dart';

const _menuWidth = 280.0;

class const QueryChip({
  super.key,
  final IconData? icon,
  required final String label,
  required final VoidCallback onTap,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return TapButton(
      onTap: onTap,
      child: Container(
        height: 24,
        padding: const .symmetric(horizontal: WsMetrics.space3),
        decoration: BoxDecoration(
          color: ws.accentSubtle,
          borderRadius: .circular(WsMetrics.radiusRound),
        ),
        child: Row(
          mainAxisSize: .min,
          children: [
            if (icon case final icon?) ...[
              Icon(icon, size: 12, color: ws.accent),
              const SizedBox(width: WsMetrics.space2),
            ],
            ConstrainedBox(
              constraints: const BoxConstraints(maxWidth: 240),
              child: OneLine(label, smallStyle(ws.accent)),
            ),
          ],
        ),
      ),
    );
  }
}

String sortDirection(BridgeField field, BridgeSort sort) =>
    switch (field.kind.valueKind) {
      .id when field.prefix.isNotEmpty =>
        sort.descending ? 'Newest first' : 'Oldest first',
      _ => sort.descending ? 'Descending' : 'Ascending',
    };

Menu queryMenu(List<MenuEntry> entries) => Menu(
  key: const Key('table query menu'),
  width: _menuWidth,
  entries: entries,
);

MenuRow queryChoice(
  VoidCallback close,
  IconData icon,
  String label,
  VoidCallback select, {
  bool checked = false,
}) => MenuRow(
  icon: icon,
  label: label,
  checked: checked,
  onTap: () {
    close();
    select();
  },
);

Widget _remove(BuildContext context, String key, VoidCallback onTap) =>
    TapButton(
      key: Key(key),
      label: 'Remove',
      onTap: onTap,
      child: Icon(LucideIcons.x, size: 14, color: context.ws.textMuted),
    );

class const SortMenu({
  super.key,
  required final List<BridgeField> fields,
  required final List<BridgeSort> sorts,
  required final void Function(String field, bool? descending) onSet,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final sortable = [
      for (final field in fields)
        if (field.kind.rules.sorted) field,
    ];
    final sorted = {for (final sort in sorts) sort.field};
    final addable = [
      for (final field in sortable)
        if (!sorted.contains(field.id)) field,
    ];
    return queryMenu([
      for (final (at, sort) in sorts.indexed)
        if (fields.byId(sort.field) case final field?)
          MenuRow(
            icon: field.shown.icon,
            label: field.name,
            detail: sortDirection(field, sort),
            onTap: () => onSet(sort.field, !sort.descending),
            trailing: _remove(
              context,
              'remove sort $at',
              () => onSet(sort.field, null),
            ),
          ),
      if (addable.isNotEmpty) ...[
        if (sorts.isNotEmpty) const MenuDivider(),
        const MenuHeading('Add a sort'),
        for (final field in addable)
          MenuRow(
            icon: field.shown.icon,
            label: field.name,
            onTap: () => onSet(field.id, false),
          ),
      ],
    ]);
  }
}

class const CardFieldsMenu({
  super.key,
  required final List<BridgeField> fields,
  required final List<BridgeField> shown,
  required final bool custom,
  required final void Function(String? field, {bool on}) onSet,
  final VoidCallback? onAll,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ids = {for (final field in shown) field.id};
    return queryMenu([
      for (final field in fields)
        MenuRow(
          key: Key('card field ${field.id}'),
          icon: field.shown.icon,
          label: field.name,
          checked: ids.contains(field.id),
          onTap: () => onSet(field.id, on: !ids.contains(field.id)),
        ),
      if (custom) ...[
        const MenuDivider(),
        MenuRow(
          icon: LucideIcons.undo2,
          label: 'Default fields',
          onTap: () => onSet(null),
        ),
      ],
      if (onAll case final all?) ...[
        const MenuDivider(),
        MenuRow(
          icon: LucideIcons.layoutList,
          label: 'Fields of the Tables…',
          onTap: all,
        ),
      ],
    ]);
  }
}
