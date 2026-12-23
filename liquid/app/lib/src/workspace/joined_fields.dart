part of 'joined_dialogs.dart';

const _rowHeight = 36.0;

Future<void> showJoinedFields(
  BuildContext context, {
  required String title,
  required ValueListenable<BridgeJoinedTables?> joined,
  required JoinedData Function() data,
  String? column,
  bool values = false,
}) => showDialog<void>(
  context: context,
  barrierColor: context.ws.scrim,
  builder: (_) => _FieldsDialog(
    title: title,
    joined: joined,
    data: data,
    column: column,
    values: values,
  ),
);

String _plain(String name) => name.trim().toLowerCase();

typedef _Clash = ({BridgeColumnMember member, BridgeField field});

class _FieldsDialog extends StatefulWidget {
  const _FieldsDialog({
    required this.title,
    required this.joined,
    required this.data,
    required this.column,
    required this.values,
  });

  final String title;
  final ValueListenable<BridgeJoinedTables?> joined;
  final JoinedData Function() data;
  final String? column;
  final bool values;

  @override
  State<_FieldsDialog> createState() => _FieldsDialogState();
}

class _FieldsDialogState extends State<_FieldsDialog> {
  late String? _open = widget.column;
  late String? _values = widget.values ? widget.column : null;
  final _root = FocusNode(debugLabel: 'Fields of the View');

  @override
  void initState() {
    super.initState();
    afterBuild(_root.requestFocus);
  }

  @override
  void dispose() {
    _root.dispose();
    super.dispose();
  }

  void _close() => Navigator.of(context).pop();

  @override
  Widget build(BuildContext context) => _framed(
    key: const Key('view fields'),
    width: _fieldsWidth,
    onClose: _close,
    child: Focus(
      focusNode: _root,
      child: ValueListenableBuilder(
        valueListenable: widget.joined,
        builder: (context, joined, _) {
          if (joined == null) return const LoadingRow();
          final data = widget.data();
          final column = joined.column(_values);
          return Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              DialogHeader(
                title: column == null
                    ? Text('Fields in “${titled(widget.title)}”')
                    : Text.rich(
                        TextSpan(
                          text: 'Fields › ',
                          style: TextStyle(color: context.ws.textMuted),
                          children: [
                            TextSpan(
                              text: 'Values of ${titled(column.field.name)}',
                              style: TextStyle(color: context.ws.text),
                            ),
                          ],
                        ),
                      ),
                actions: const [],
                backTo: 'Fields',
                onBack: column == null
                    ? null
                    : () => setState(() => _values = null),
                onClose: _close,
              ),
              Flexible(
                child: column == null
                    ? _FieldsList(
                        data: data,
                        open: _open,
                        onOpen: (id) =>
                            setState(() => _open = _open == id ? null : id),
                        onValues: (id) => setState(() => _values = id),
                      )
                    : _ValuesList(data: data, column: column),
              ),
              Padding(
                padding: const EdgeInsets.fromLTRB(
                  WsMetrics.space5,
                  WsMetrics.space3,
                  WsMetrics.space5,
                  WsMetrics.space5,
                ),
                child: Row(
                  children: [
                    Expanded(
                      child: Text(
                        column == null
                            ? 'Names and types in the Tables stay as they are.'
                            : _dropExample(data, column),
                        style: compactStyle(context.ws.textMuted),
                      ),
                    ),
                    PrimaryButton(label: 'Done', onPressed: _close),
                  ],
                ),
              ),
            ],
          );
        },
      ),
    ),
  );
}

class _FieldsList extends StatelessWidget {
  const _FieldsList({
    required this.data,
    required this.open,
    required this.onOpen,
    required this.onValues,
  });

  final JoinedData data;
  final String? open;
  final ValueChanged<String> onOpen;
  final ValueChanged<String> onValues;

  bool _alike(BridgeJoinedColumn a, BridgeJoinedColumn b) {
    Set<String> names(BridgeJoinedColumn column) => {
      for (final member in column.members)
        _plain(data.nativeOf(member.table, column.field.id)?.name ?? ''),
    };
    return names(a).intersection(names(b)).isNotEmpty;
  }

  Map<String, List<_Clash>> _clashes(List<BridgeJoinedColumn> columns) {
    final found = <String, List<_Clash>>{};
    for (final (at, column) in columns.indexed) {
      if (!column.check) continue;
      final main = columns
          .take(at)
          .where(
            (other) =>
                other.field.kind != column.field.kind && _alike(other, column),
          )
          .firstOrNull;
      if (main == null) continue;
      for (final member in column.members) {
        final field = data.nativeOf(member.table, column.field.id);
        if (field == null) continue;
        (found[main.field.id] ??= []).add((member: member, field: field));
      }
    }
    return found;
  }

  @override
  Widget build(BuildContext context) {
    final columns = data.joined.columns;
    final clashes = _clashes(columns);
    bool together(int at, BridgeJoinedColumn column) =>
        at == 0 ||
        column.field.id == tableColumn ||
        column.members.length > 1 ||
        clashes.containsKey(column.field.id);
    Widget row(int at, BridgeJoinedColumn column) => _FieldRow(
      key: ValueKey('field ${column.field.id}'),
      data: data,
      column: column,
      title: at == 0,
      clashes: clashes[column.field.id] ?? const [],
      open: open == column.field.id,
      onOpen: () => onOpen(column.field.id),
      onValues: () => onValues(column.field.id),
    );
    final alone = [
      for (final (at, column) in columns.indexed)
        if (!together(at, column)) row(at, column),
    ];
    return ListView(
      shrinkWrap: true,
      padding: const EdgeInsets.symmetric(
        horizontal: WsMetrics.space5,
        vertical: WsMetrics.space3,
      ),
      children: [
        for (final (at, column) in columns.indexed)
          if (together(at, column)) row(at, column),
        if (alone.isNotEmpty) ...[
          Padding(
            padding: const EdgeInsets.only(
              top: WsMetrics.space4,
              bottom: WsMetrics.space1,
            ),
            child: Text(
              'Only in one Table',
              style: smallStyle(context.ws.textFaint),
            ),
          ),
          ...alone,
        ],
      ],
    );
  }
}

class _FieldRow extends StatelessWidget {
  const _FieldRow({
    super.key,
    required this.data,
    required this.column,
    required this.title,
    required this.clashes,
    required this.open,
    required this.onOpen,
    required this.onValues,
  });

  final JoinedData data;
  final BridgeJoinedColumn column;
  final bool title;
  final List<_Clash> clashes;
  final bool open;
  final VoidCallback onOpen;
  final VoidCallback onValues;

  BridgeField get _field => column.field;

  bool get _builtIn => _field.id == tableColumn;

  bool get _opens => !title && !_builtIn;

  String get _tables => _builtIn
      ? data.joined.tables.map((table) => titled(table.name)).join(', ')
      : column.members
            .map((member) => data.nameOf(member.table))
            .toSet()
            .join(', ');

  void _write(BridgeMutation change) =>
      unawaited(data.write(change).then((_) {}, onError: (_) {}));

  String _clashText() {
    final parts = [
      '${fieldKindName(_field.kind)} in $_tables',
      for (final clash in clashes)
        '${fieldKindName(clash.field.kind).toLowerCase()} in '
            '${data.nameOf(clash.member.table)}',
    ];
    return parts.join(', ');
  }

  Widget _detail(BuildContext context) {
    final ws = context.ws;
    final muted = compactStyle(ws.textMuted);
    if (title) {
      return cellText(
        column.members
            .map((member) => data.nativeOf(member.table, _field.id)?.name)
            .map(titled)
            .toSet()
            .join(' · '),
        style: muted,
      );
    }
    if (clashes.isNotEmpty) {
      return Row(
        spacing: WsMetrics.space2,
        children: [
          Icon(LucideIcons.triangleAlert, size: 14, color: ws.warning),
          Flexible(
            child: cellText(_clashText(), style: compactStyle(ws.warning)),
          ),
        ],
      );
    }
    return cellText(_tables, style: muted);
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final name = titled(_field.name);
    return DecoratedBox(
      decoration: ruledBox(ws),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          SizedBox(
            height: _rowHeight,
            child: Row(
              children: [
                Expanded(
                  child: Semantics(
                    button: _opens,
                    expanded: _opens ? open : null,
                    child: InkWell(
                      key: Key('open field ${_field.id}'),
                      onTap: _opens ? onOpen : null,
                      child: Row(
                        children: [
                          Icon(
                            fieldKindIcon(_field.kind),
                            size: 14,
                            color: ws.textFaint,
                          ),
                          const SizedBox(width: WsMetrics.space3),
                          SizedBox(
                            width: 200,
                            child: cellText(name, style: uiStyle(ws.text)),
                          ),
                          const SizedBox(width: WsMetrics.space3),
                          Expanded(child: _detail(context)),
                        ],
                      ),
                    ),
                  ),
                ),
                if (_field.kind == BridgeFieldKind.select &&
                    column.members.length > 1)
                  Padding(
                    padding: const EdgeInsets.symmetric(
                      horizontal: WsMetrics.space3,
                    ),
                    child: _Link(
                      key: Key('values ${_field.id}'),
                      label: 'Values…',
                      onTap: onValues,
                    ),
                  ),
                EntrySwitch(
                  name: name,
                  label: 'Show $name',
                  on: column.shown,
                  markOnly: true,
                  onChanged: title
                      ? null
                      : (on) => _write(
                          data.changeView(
                            BridgeMutationKind.showColumn,
                            column: _field.id,
                            on: on,
                          ),
                        ),
                ),
              ],
            ),
          ),
          if (open && _opens)
            Padding(
              padding: const EdgeInsets.fromLTRB(
                24,
                WsMetrics.space1,
                0,
                WsMetrics.space3,
              ),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                spacing: WsMetrics.space2,
                children: [
                  for (final table in data.joined.tables)
                    _TableField(
                      data: data,
                      column: column,
                      table: table,
                      clash: clashes
                          .where((clash) => clash.member.table == table.id)
                          .firstOrNull,
                      onChange: _write,
                    ),
                  for (final clash in clashes)
                    if (_changes(clash))
                      _ConversionBox(
                        key: ValueKey(
                          '${clash.member.table} ${clash.field.id}',
                        ),
                        data: data,
                        clash: clash,
                        to: _field.kind,
                        several: _field.several,
                        onChange: _write,
                      ),
                ],
              ),
            ),
        ],
      ),
    );
  }

  static const _convertible = {
    BridgeFieldKind.text,
    BridgeFieldKind.number,
    BridgeFieldKind.select,
    BridgeFieldKind.date,
    BridgeFieldKind.checkbox,
  };

  bool _changes(_Clash clash) =>
      _convertible.contains(clash.field.kind) &&
      _convertible.contains(_field.kind);
}

class _Link extends StatelessWidget {
  const _Link({super.key, required this.label, required this.onTap});

  final String label;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) => InkWell(
    onTap: onTap,
    borderRadius: BorderRadius.circular(WsMetrics.radius),
    child: Text(label, style: compactStyle(context.ws.accent)),
  );
}

class _TableField extends StatelessWidget {
  const _TableField({
    required this.data,
    required this.column,
    required this.table,
    required this.clash,
    required this.onChange,
  });

  final JoinedData data;
  final BridgeJoinedColumn column;
  final BridgeJoinedTable table;
  final _Clash? clash;
  final ValueChanged<BridgeMutation> onChange;

  List<BridgeField> _offered() {
    final title = table.fields.firstOrNull?.id;
    final fitting = {
      for (final known in data.joined.columns)
        if (known.field.kind == column.field.kind)
          for (final member in known.members)
            if (member.table == table.id && member.field != title) member.field,
    };
    return [
      for (final field in table.fields)
        if (fitting.contains(field.id)) field,
    ];
  }

  void _join(String field, String? into) => onChange(
    data.changeView(
      BridgeMutationKind.joinField,
      table: table.id,
      field: field,
      column: into,
    ),
  );

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final id = column.field.id;
    final native = data.nativeOf(table.id, id);
    final name = titled(column.field.name);
    final only = column.members.length == 1 && native != null;
    return Row(
      spacing: WsMetrics.space3,
      children: [
        SizedBox(
          width: 140,
          child: cellText(
            titled(table.name),
            style: compactStyle(ws.textMuted),
          ),
        ),
        QueryAnchor(
          menu: (close) {
            void run(VoidCallback change) {
              close();
              change();
            }

            return Menu(
              key: const Key('table field menu'),
              width: 250,
              entries: [
                if (!only)
                  MenuRow(
                    label: 'Nothing',
                    checked: native == null,
                    onTap: () => run(() {
                      if (native != null) _join(native.id, null);
                    }),
                  ),
                for (final field in _offered())
                  MenuRow(
                    icon: fieldKindIcon(field.kind),
                    label: titled(field.name),
                    checked: field.id == native?.id,
                    onTap: () => run(() {
                      if (field.id != native?.id) _join(field.id, id);
                    }),
                  ),
                if (native == null && addable.contains(column.field.kind)) ...[
                  const MenuDivider(),
                  MenuRow(
                    icon: LucideIcons.plus,
                    label: 'Add “$name” to ${titled(table.name)}',
                    onTap: () => run(
                      () => unawaited(
                        data
                            .addField(table.id, column.field)
                            .then((_) {}, onError: (_) {}),
                      ),
                    ),
                  ),
                ],
              ],
            );
          },
          anchor: (toggle, open) => Semantics(
            button: true,
            label:
                '${titled(table.name)}: '
                '${native == null ? 'Nothing' : titled(native.name)}',
            child: InkWell(
              key: Key('field of ${table.id}'),
              onTap: toggle,
              child: ExcludeSemantics(
                child: Container(
                  height: 26,
                  constraints: const BoxConstraints(maxWidth: 260),
                  padding: const EdgeInsets.symmetric(
                    horizontal: WsMetrics.space3,
                  ),
                  decoration: roundedBox(
                    null,
                    border: open ? ws.focus : ws.borderStrong,
                  ),
                  child: Row(
                    mainAxisSize: MainAxisSize.min,
                    spacing: WsMetrics.space2,
                    children: [
                      if (native != null)
                        Icon(
                          fieldKindIcon(native.kind),
                          size: 14,
                          color: ws.textFaint,
                        ),
                      Flexible(
                        child: cellText(
                          native == null ? 'Nothing' : titled(native.name),
                          style: compactStyle(ws.text),
                        ),
                      ),
                      Icon(
                        LucideIcons.chevronDown,
                        size: 14,
                        color: ws.textFaint,
                      ),
                    ],
                  ),
                ),
              ),
            ),
          ),
        ),
        if (clash case final clash?)
          Expanded(
            child: cellText(
              '“${titled(clash.field.name)}” is '
              '${_kindWords(clash.field.kind)} there.',
              style: compactStyle(ws.textMuted),
            ),
          ),
      ],
    );
  }
}

String _kindWords(BridgeFieldKind kind) => switch (kind) {
  BridgeFieldKind.text => 'text',
  BridgeFieldKind.number => 'a number',
  BridgeFieldKind.select => 'a select field',
  BridgeFieldKind.date => 'a date',
  BridgeFieldKind.checkbox => 'a checkbox',
  BridgeFieldKind.file => 'a file field',
  BridgeFieldKind.formula => 'a formula',
  BridgeFieldKind.button => 'a button',
  BridgeFieldKind.link => 'a link',
};

class _ConversionBox extends StatefulWidget {
  const _ConversionBox({
    super.key,
    required this.data,
    required this.clash,
    required this.to,
    required this.several,
    required this.onChange,
  });

  final JoinedData data;
  final _Clash clash;
  final BridgeFieldKind to;
  final bool several;
  final ValueChanged<BridgeMutation> onChange;

  @override
  State<_ConversionBox> createState() => _ConversionBoxState();
}

class _ConversionBoxState extends State<_ConversionBox> {
  BridgeConversion? _told;

  String get _table => widget.clash.member.table;
  BridgeField get _field => widget.clash.field;

  @override
  void initState() {
    super.initState();
    unawaited(_tell());
  }

  Future<void> _tell() async {
    final state = widget.data.views.state;
    try {
      final answer = await widget.data.read(
        query(
          BridgeQueryKind.conversion,
          block: _table,
          field: _field.id,
          fieldKind: widget.to,
          several: widget.several,
        ),
      );
      if (mounted) setState(() => _told = answer.conversion);
    } on Object catch (error) {
      state.readFailed(error);
    }
  }

  String _text(BridgeConversion told) {
    final state = widget.data.views.state;
    final area = state.areas.value
        .byId(state.tables.value.byId(_table)?.area)
        ?.name;
    final numbers = widget.data.numbers;
    final kept = told.values - told.fitting;
    final fits = switch (widget.to) {
      BridgeFieldKind.number => 'numbers',
      BridgeFieldKind.date => 'dates',
      BridgeFieldKind.checkbox => 'yes or no',
      _ => null,
    };
    final quoted = told.kept.map((text) => '“$text”').toList();
    final named = kept > quoted.length
        ? '${quoted.join(', ')} and ${numbers.format(kept - quoted.length)} '
              'more'
        : quoted.length < 2
        ? quoted.join()
        : '${quoted.take(quoted.length - 1).join(', ')} and ${quoted.last}';
    final sums = widget.to == BridgeFieldKind.number
        ? ' and ${kept == 1 ? 'is' : 'are'} left out of sums'
        : '';
    return [
      if (told.values == 0)
        'It holds no values yet.'
      else if (fits == null)
        'Its ${numbers.format(told.values)} values are kept.'
      else
        '${numbers.format(told.fitting)} of ${numbers.format(told.values)} '
            'values are $fits.',
      if (kept > 0) '$named ${kept == 1 ? 'stays' : 'stay'} as text$sums.',
      'This changes the Table for everyone'
          '${area == null ? '' : ' in ${titled(area)}'}.',
    ].join(' ');
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final data = widget.data;
    final told = _told;
    final table = data.nameOf(_table);
    return Container(
      padding: const EdgeInsets.all(WsMetrics.space4),
      decoration: roundedBox(null, border: ws.border),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        spacing: WsMetrics.space2,
        children: [
          Text(
            'Make “${titled(_field.name)}” ${_kindWords(widget.to)} in $table?',
            style: compactStyle(ws.text, WsMetrics.fwSemibold),
          ),
          if (told == null)
            const LoadingRow()
          else
            Text(_text(told), style: compactStyle(ws.textMuted)),
          Row(
            spacing: WsMetrics.space3,
            children: [
              SecondaryButton(
                label: 'Keep apart',
                onPressed: () => widget.onChange(
                  data.changeView(
                    BridgeMutationKind.joinField,
                    table: _table,
                    field: _field.id,
                  ),
                ),
              ),
              SecondaryButton(
                label: 'Change to ${fieldKindName(widget.to)}',
                color: ws.text,
                disabledReason: 'Its values are being read',
                onPressed: told == null
                    ? null
                    : () => widget.onChange(
                        data
                            .table(_table)
                            .change(
                              BridgeMutationKind.setFieldKind,
                              field: _field.id,
                              fieldKind: widget.to,
                              on: widget.several,
                            ),
                      ),
              ),
            ],
          ),
        ],
      ),
    );
  }
}
