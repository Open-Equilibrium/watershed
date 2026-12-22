part of 'joined_dialogs.dart';

const _valueHeight = 42.0;

BridgeOption? _optionOf(
  JoinedData data,
  BridgeJoinedColumn column,
  BridgeValueMember member,
) => data
    .nativeOf(member.table, column.field.id)
    ?.options
    .where((option) => option.id == member.option)
    .firstOrNull;

String _dropExample(JoinedData data, BridgeJoinedColumn column) {
  for (final value in column.field.options) {
    final seen = <String>{};
    for (final member in column.values) {
      if (member.value != value.id || !seen.add(member.table)) continue;
      final option = _optionOf(data, column, member);
      if (option != null && _plain(option.name) != _plain(value.name)) {
        return 'A card dropped on ${titled(value.name)} becomes '
            '“${titled(option.name)}” in ${data.nameOf(member.table)}.';
      }
    }
  }
  return 'Names and values in the Tables stay as they are.';
}

class _ValuesList extends StatelessWidget {
  const _ValuesList({required this.data, required this.column});

  final JoinedData data;
  final BridgeJoinedColumn column;

  void _write(BridgeMutation change) =>
      unawaited(data.write(change).then((_) {}, onError: (_) {}));

  void _reorder(int from, int to) {
    final values = [for (final option in column.field.options) option.id];
    final moved = values.removeAt(from);
    values.insert(to, moved);
    _write(
      data.changeView(
        BridgeMutationKind.orderValues,
        column: column.field.id,
        values: values,
      ),
    );
  }

  Widget _chip(
    BuildContext context,
    BridgeOption value,
    BridgeValueMember member,
  ) {
    final ws = context.ws;
    final option = _optionOf(data, column, member);
    if (option == null) return const SizedBox.shrink();
    final table = data.nameOf(member.table);
    void show(String? under) => _write(
      data.changeView(
        BridgeMutationKind.joinValue,
        table: member.table,
        option: member.option,
        value: under,
      ),
    );
    final alone =
        column.values.where((other) => other.value == value.id).length == 1;
    return QueryAnchor(
      menu: (close) => Menu(
        key: const Key('value menu'),
        width: 260,
        entries: [
          MenuHeading('Show “${titled(option.name)}” under'),
          MenuRow(
            label: 'Its own column',
            checked: alone,
            onTap: () {
              close();
              if (!alone) show(null);
            },
          ),
          for (final other in column.field.options)
            if (!alone || other.id != value.id)
              MenuRow(
                label: titled(other.name),
                checked: other.id == value.id,
                onTap: () {
                  close();
                  if (other.id != value.id) show(other.id);
                },
              ),
        ],
      ),
      anchor: (toggle, open) => Semantics(
        button: true,
        label: '$table: ${titled(option.name)}',
        child: InkWell(
          key: Key('value ${member.table} ${member.option}'),
          onTap: toggle,
          child: ExcludeSemantics(
            child: Container(
              height: 26,
              constraints: const BoxConstraints(maxWidth: 220),
              padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space3),
              decoration: roundedBox(
                null,
                border: open ? ws.focus : ws.borderStrong,
              ),
              child: Row(
                mainAxisSize: MainAxisSize.min,
                spacing: WsMetrics.space2,
                children: [
                  Flexible(
                    child: cellText(table, style: compactStyle(ws.textMuted)),
                  ),
                  Flexible(
                    child: cellText(
                      titled(option.name),
                      style: compactStyle(ws.text),
                    ),
                  ),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }

  void _addTo(String table, BridgeOption value) {
    final field = data.nativeOf(table, column.field.id);
    if (field == null) return;
    _write(
      data
          .table(table)
          .change(
            BridgeMutationKind.addOption,
            field: field.id,
            text: value.name,
            color: value.color,
          ),
    );
  }

  Widget? _lacking(BuildContext context, BridgeOption value) {
    final has = {
      for (final member in column.values)
        if (member.value == value.id) member.table,
    };
    final lacking = [
      for (final member in column.members)
        if (!has.contains(member.table) &&
            data.nativeOf(member.table, column.field.id)?.kind ==
                BridgeFieldKind.select)
          member.table,
    ];
    if (lacking.isEmpty) return null;
    final where = lacking.length == 1
        ? data.nameOf(lacking.single)
        : '${lacking.length} Tables';
    return Row(
      mainAxisSize: MainAxisSize.min,
      spacing: WsMetrics.space2,
      children: [
        ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: 180),
          child: cellText(
            'Not in $where.',
            style: compactStyle(context.ws.textMuted),
          ),
        ),
        if (lacking.length == 1)
          _Link(
            key: Key('add value ${value.id}'),
            label: 'Add it',
            onTap: () => _addTo(lacking.single, value),
          )
        else
          QueryAnchor(
            menu: (close) => Menu(
              width: 250,
              entries: [
                MenuHeading('Add “${titled(value.name)}” to'),
                for (final table in lacking)
                  MenuRow(
                    icon: LucideIcons.table,
                    label: data.nameOf(table),
                    onTap: () {
                      close();
                      _addTo(table, value);
                    },
                  ),
              ],
            ),
            anchor: (toggle, _) => _Link(
              key: Key('add value ${value.id}'),
              label: 'Add it…',
              onTap: toggle,
            ),
          ),
      ],
    );
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final values = column.field.options;
    return ReorderableListView.builder(
      shrinkWrap: true,
      buildDefaultDragHandles: false,
      padding: const EdgeInsets.symmetric(
        horizontal: WsMetrics.space5,
        vertical: WsMetrics.space3,
      ),
      itemCount: values.length,
      onReorderItem: _reorder,
      itemBuilder: (context, index) {
        final value = values[index];
        return Container(
          key: ValueKey('value ${value.id}'),
          constraints: const BoxConstraints(minHeight: _valueHeight),
          padding: const EdgeInsets.symmetric(vertical: WsMetrics.space2),
          decoration: ruledBox(ws),
          child: Row(
            children: [
              ReorderableDragStartListener(
                index: index,
                child: MouseRegion(
                  cursor: SystemMouseCursors.grab,
                  child: Icon(
                    LucideIcons.gripVertical,
                    size: 14,
                    color: ws.textFaint,
                  ),
                ),
              ),
              const SizedBox(width: WsMetrics.space3),
              SizedBox(
                width: 176,
                child: Align(
                  alignment: Alignment.centerLeft,
                  child: OptionTag(value),
                ),
              ),
              Expanded(
                child: Wrap(
                  spacing: WsMetrics.space2,
                  runSpacing: WsMetrics.space2,
                  children: [
                    for (final member in column.values)
                      if (member.value == value.id)
                        _chip(context, value, member),
                  ],
                ),
              ),
              ?_lacking(context, value),
            ],
          ),
        );
      },
    );
  }
}
