part of 'table_import_dialog.dart';

typedef _KindChoice = ({
  BridgeFieldKind kind,
  bool several,
  String? table,
  String label,
});

class const ImportColumn({
  super.key,
  required final TableImportModel model,
  required final BridgeColumnCheck column,
  required final int at,
}) extends StatefulWidget {
  @override
  State<ImportColumn> createState() => _ImportColumnState();
}

class _ImportColumnState() extends State<ImportColumn> {
  late final _name = TextEditingController(text: widget.column.name);
  Timer? _typing;

  BridgeColumnCheck get _column => widget.column;
  BridgeColumnChoice get _choice => widget.model.columnChoice(widget.at);

  @override
  void dispose() {
    _typing?.cancel();
    _name.dispose();
    super.dispose();
  }

  void _set(BridgeColumnChoice choice) {
    final typed = _name.text.trim();
    final named = _column.to == .new_ && typed != _column.name;
    _typing?.cancel();
    widget.model.setColumn(
      widget.at,
      named && typed.isNotEmpty ? choice.called(typed) : choice,
    );
  }

  void _typed(String _) {
    _typing?.cancel();
    _typing = Timer(const Duration(milliseconds: 300), () => _set(_choice));
  }

  List<_KindChoice> get _kinds {
    final model = widget.model;
    final sheets = model.check?.sheets ?? const [];
    _KindChoice plain(BridgeFieldKind kind, {bool several = false}) => (
      kind: kind,
      several: several,
      table: null,
      label: several ? 'Select, several values' : fieldKindName(kind),
    );
    return [
      plain(.text),
      plain(.number),
      plain(.date),
      plain(.checkbox),
      plain(.select),
      plain(.select, several: true),
      for (final (at, sheet) in sheets.indexed)
        if (at != model.at && !sheet.skip && sheet.columns.isNotEmpty)
          (
            kind: BridgeFieldKind.link,
            several: false,
            table: sheet.id,
            label: 'Link to ${titled(sheet.table)}',
          ),
    ];
  }

  bool _same(_KindChoice choice) =>
      choice.kind == _column.kind &&
      choice.several == _column.several &&
      choice.table == _column.table;

  String get _kindLabel {
    final column = _column;
    final options = column.options.length;
    return switch (column.kind) {
      .number => switch (column.format) {
        BridgeNumberFormat(style: .currency, :final currency) =>
          'Number, ${NumberFormat.simpleCurrency(name: currency).currencySymbol}',
        BridgeNumberFormat(style: .percent) => 'Number, %',
        _ => 'Number',
      },
      .link when column.linked != null => 'Link to ${titled(column.linked!)}',
      .select when column.to == .new_ => [
        'Select',
        if (column.several) 'several values',
        counted(options, 'option'),
      ].join(', '),
      final kind => fieldKindName(kind),
    };
  }

  Widget _kindPick() => MenuButton<VoidCallback>(
    key: Key('import kind ${widget.at}'),
    fromChecked: true,
    onSelected: (run) => run(),
    entries: (choose) => [
      for (final kind in _kinds)
        MenuRow(
          icon: fieldKindIcon(kind.kind),
          label: kind.label,
          checked: _column.to == .new_ && _same(kind),
          onTap: () => choose(
            () => _set(
              _choice
                  .going(.new_)
                  .as(kind.kind, several: kind.several, table: kind.table),
            ),
          ),
        ),
      const MenuDivider(),
      MenuRow(
        label: 'Leave out',
        checked: _column.to == .leaveOut,
        onTap: () => choose(() => _set(_choice.going(.leaveOut))),
      ),
    ],
    child: _column.to == .leaveOut
        ? const _PickFace(label: 'Leave out')
        : _PickFace(label: _kindLabel, icon: fieldKindIcon(_column.kind)),
  );

  Widget _fieldPick(BuildContext context) => MenuButton<BridgeColumnChoice>(
    key: Key('import field ${widget.at}'),
    fromChecked: true,
    onSelected: _set,
    entries: (choose) => [
      for (final field in widget.model.fieldsOf(widget.model.at))
        MenuRow(
          icon: fieldKindIcon(field.kind),
          label: titled(field.name),
          checked: _column.into == field.id,
          onTap: () => choose(_choice.going(.field, field: field.id)),
        ),
      const MenuDivider(),
      MenuRow(
        icon: LucideIcons.plus,
        label: 'New field',
        checked: _column.to == .new_,
        onTap: () => choose(_choice.going(.new_)),
      ),
      MenuRow(
        label: 'Leave out',
        checked: _column.to == .leaveOut,
        onTap: () => choose(_choice.going(.leaveOut)),
      ),
    ],
    child: switch (_column.to) {
      .leaveOut => const _PickFace(label: 'Leave out'),
      .new_ => const _PickFace(label: 'New field', icon: LucideIcons.plus),
      .field => _PickFace(
        label: titled(_column.field),
        icon: fieldKindIcon(_column.kind),
      ),
    },
  );

  Widget _nameField(BuildContext context) {
    final ws = context.ws;
    return TextField(
      key: Key('import name ${widget.at}'),
      controller: _name,
      onChanged: _typed,
      style: compactStyle(ws.text),
      decoration: InputDecoration(
        isDense: true,
        contentPadding: const .symmetric(
          horizontal: WsMetrics.space2,
          vertical: 7,
        ),
        border: OutlineInputBorder(
          borderRadius: .circular(WsMetrics.radius),
          borderSide: BorderSide(color: ws.border),
        ),
      ),
    );
  }

  Widget _inFile(BuildContext context) {
    final ws = context.ws;
    final samples = _column.samples;
    return Column(
      crossAxisAlignment: .start,
      children: [
        Text(
          _column.name,
          maxLines: 1,
          overflow: .ellipsis,
          style: compactStyle(ws.text, WsMetrics.fwSemibold),
        ),
        Text(
          samples.isEmpty ? 'empty' : samples.join(' · '),
          maxLines: 1,
          overflow: .ellipsis,
          style: smallStyle(ws.textMuted),
        ),
      ],
    );
  }

  static const _dayParts = {
    true: 'day, month, year',
    false: 'month, day, year',
  };

  List<Widget> _notes(BuildContext context) {
    final ws = context.ws;
    final column = _column;
    final muted = compactStyle(ws.textMuted);
    final said = <String>[
      if (column.fillsItself)
        '“${titled(column.name)}” fills itself in Liquid, so this column stays '
            'out.',
      if (column.linked case final linked? when column.misfit == null)
        'All names are in ${titled(linked)}.',
      if (column.errors > 0)
        '${counted(column.errors, 'error value')} such as #N/A '
            '${column.errors == 1 ? 'becomes' : 'become'} empty.',
      if (column.times > 0 && column.kind == .date)
        'The time of day is left out.',
      if (column.to == .field && column.options.isNotEmpty)
        'New ${column.options.length == 1 ? 'option' : 'options'}: '
            '${column.options.take(5).join(', ')}'
            '${column.options.length > 5 ? ' and ${format.grouped(column.options.length - 5)} more' : ''}.',
    ];
    Widget turned(String now, String other) => Wrap(
      crossAxisAlignment: .center,
      children: [
        Text(now, style: muted),
        GhostButton(
          label: other,
          onPressed: () => _set(_choice.reading(turned: !_choice.turned)),
        ),
      ],
    );
    return [
      for (final text in said) Text(text, style: muted),
      if (column.kind == .date && column.unsure)
        turned(
          'Read as ${_dayParts[column.dayFirst]}.',
          'Read as ${_dayParts[!column.dayFirst]}',
        )
      else if (column.kind == .date &&
          column.samples.any((day) => !day.startsWith(RegExp(r'\d{4}'))))
        Text('Read as ${_dayParts[column.dayFirst]}.', style: muted),
      if (column.kind == .number && column.unsure)
        turned(
          'Read with a decimal ${column.decimal == ',' ? 'comma' : 'point'}.',
          'Read with a decimal ${column.decimal == ',' ? 'point' : 'comma'}',
        ),
      if (column.times > 0 && column.kind == .text && column.to == .new_)
        Segments(
          options: const [(false, 'Keep as text'), (true, 'Keep the day')],
          selected: false,
          onSelect: (day) {
            if (day) _set(_choice.as(.date));
          },
        ),
      if (column.misfit case final misfit?) ..._misfit(context, misfit),
    ];
  }

  List<Widget> _misfit(BuildContext context, BridgeColumnMisfit misfit) {
    final rows = widget.model.sheet?.rows ?? misfit.count;
    final question = BridgePasteQuestion(
      field: _column.field,
      problem: misfit.problem,
      table: misfit.table,
      mayAdd: misfit.mayAdd,
      rows: const [],
      count: misfit.count,
      examples: misfit.examples,
      asText: misfit.asText,
    );
    final canTurn = _column.to == .new_ && _column.kind != .text;
    return [
      Text(
        '${misfitText(question, rows)}.',
        style: compactStyle(context.ws.warning),
      ),
      Align(
        alignment: .centerLeft,
        child: Segments<BridgeImportMisfit?>(
          options: [
            if (misfit.mayAdd) (.addRows, 'Add as rows'),
            if (misfit.asText case final name?)
              (.asText, 'Add as text in “$name”'),
            (.empty, 'Leave empty'),
            if (canTurn) (null, 'Make the field Text'),
          ],
          selected: misfit.answer,
          wrap: true,
          onSelect: (answer) => _set(
            answer == null
                ? _choice.as(.text)
                : _choice.reading(misfits: answer),
          ),
        ),
      ),
    ];
  }

  @override
  Widget build(BuildContext context) {
    final existing = widget.model.sheet?.into != null;
    final arrow = Icon(
      LucideIcons.arrowRight,
      size: WsMetrics.iconSm,
      color: context.ws.textFaint,
    );
    final named = _column.to == .new_ ? _nameField(context) : null;
    final notes = _notes(context);
    return LayoutBuilder(
      builder: (context, room) {
        final wide = room.maxWidth >= _wide;
        final second = existing ? _fieldPick(context) : named;
        final third = existing
            ? (_column.to == .new_ ? _kindPick() : null)
            : _kindPick();
        Widget start(Widget? child) => Align(
          alignment: .centerLeft,
          child: child ?? const SizedBox.shrink(),
        );
        return Column(
          crossAxisAlignment: .stretch,
          spacing: WsMetrics.space2,
          children: [
            if (wide)
              Row(
                spacing: WsMetrics.space3,
                children: [
                  Expanded(flex: 4, child: _inFile(context)),
                  arrow,
                  Expanded(flex: 3, child: start(second)),
                  Expanded(flex: 3, child: start(third)),
                ],
              )
            else ...[
              _inFile(context),
              if (second != null || third != null)
                Row(
                  spacing: WsMetrics.space2,
                  children: [
                    arrow,
                    if (second != null) Expanded(child: start(second)),
                    if (third != null) Expanded(child: start(third)),
                  ],
                ),
            ],
            for (final note in notes)
              Padding(
                padding: const .only(left: WsMetrics.space3),
                child: note,
              ),
          ],
        );
      },
    );
  }
}
