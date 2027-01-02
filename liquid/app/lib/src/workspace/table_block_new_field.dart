part of 'table_block.dart';

typedef _FoundNote = ({String field, ShownKind kind, String from, bool first});

extension _TableBlockNewField on _TableBlockState {
  Future<void> _addField() async {
    if (_overTables) return _openFields();
    _fieldMenus.close();
    _endNaming();
    if (_cells.editing && !_cells.commit(stay: false)) return;
    _cells.leavePick();
    _cells.clear();
    _newName.clear();
    final table = _table;
    _nameInput = _state.pendingPlacementsDropped.value;
    final adding = _addingField = _createField(table);
    _update(() => _toLastField = true);
    _newNameFocus.requestFocus();
    try {
      final field = (await adding).field;
      if (!mounted || adding != _addingField) return;
      if (_database?.fields.byId(field) == null) await _readToEnd();
      if (!mounted || adding != _addingField) return;
      if (_nameInput != _state.pendingPlacementsDropped.value &&
          _newName.text.isEmpty) {
        _endNaming(drop: true);
      } else {
        _update(() => _naming = _database?.fields.byId(field)?.id);
      }
    } on Object catch (error) {
      if (mounted && adding == _addingField) _endNaming();
      table.views.state.report('Liquid did not add a field: $error');
    }
  }

  bool get _waitingForField => _addingField != null && _naming == null;

  double get _addFieldWidth =>
      _addWidth + (_waitingForField ? FieldKind.text.rules.width : 0);

  Widget _addFieldHeader() => _waitingForField
      ? Padding(
          padding: const .only(right: _addWidth),
          child: _nameEditor(),
        )
      : AddField(onTap: () => unawaited(_addField()));

  Widget _nameEditor() => Align(
    key: _nameKey,
    alignment: .centerLeft,
    child: Semantics(
      label: 'Field name',
      child: NameText(
        field: const Key('new field name'),
        controller: _newName,
        focusNode: _newNameFocus,
        selectAllOnFocus: false,
        style: compactStyle(context.ws.text),
        decoration: .collapsed(hintText: 'Field name'),
      ),
    ),
  );

  void _endNaming({bool drop = false, bool closing = false}) {
    final adding = _addingField;
    if (adding == null) return;
    _naming = null;
    _addingField = null;
    final name = _newName.text.trim();
    if (!drop && name.isNotEmpty) _nameField(_table, adding, name);
    if (!closing && mounted) _update(() {});
  }

  void _newNameFocused() {
    if (!_newNameFocus.hasFocus) _endNaming();
  }

  KeyEventResult _newNameKey(FocusNode focus, KeyEvent event) {
    final field = _naming;
    _nameInput = _state.pendingPlacementsDropped.value;
    if (event is KeyUpEvent || _addingField == null) return .ignored;
    if (!_newName.value.composing.isCollapsed) return .skipRemainingHandlers;
    switch (event.logicalKey) {
      case .enter || .numpadEnter || .arrowDown || .tab:
        _endNaming();
        final at = _fields.indexWhere((shown) => shown.id == field);
        if (at >= 0 && (_rows.count ?? 0) > 0) _cells.select(0, at);
      case .escape:
        _endNaming(drop: true);
      default:
        if (focus == _newNameFocus || HardwareKeyboard.instance.isLeadPressed) {
          return .ignored;
        }
        return beforeFrame(_newName, event);
    }
    _cells.cellsFocus.requestFocus();
    return .handled;
  }

  Future<void> _typeFound(BridgeRow row, BridgeField field, String text) async {
    final data = _dataOf(row);
    if (data == null) return;
    final typed = await data.saveTyped(
      row.id,
      field,
      text,
      _state.pendingValues.version(row),
    );
    if (data.views.state.pendingValues.refusal(data.block, row.id, field.id)
        case final why? when typed == null && why.formula == text) {
      throw why.message;
    }
    if (!mounted || typed == null) return;
    if (!typed.first && typed.turned == null) return;
    _update(
      () => _foundNote = (
        field: field.id,
        kind: switch (typed.turned) {
          final turned? => .of(turned, typed.address),
          null => field.shown,
        },
        from: text.trim(),
        first: typed.first,
      ),
    );
  }

  Widget _foundChip() {
    final note = _foundNote;
    final field = _database?.fields.byId(note?.field);
    if (note == null || field == null || field.shown != note.kind) {
      return const SizedBox.shrink();
    }
    final ws = context.ws;
    final kind = switch (note.kind) {
      .text => 'Text',
      .email => 'an Email',
      final kind => 'a ${kind.label}',
    };
    final from = note.from.length > 40
        ? '${note.from.characters.take(40)}…'
        : note.from;
    final said = [
      '“${titled(field.name)}” is $kind',
      if (note.kind == .formula)
        ' for every row.'
      else if (note.first)
        ', from “$from”.'
      else
        ' now, for “$from”.',
    ].join();
    return Padding(
      padding: const .only(top: WsMetrics.space2),
      child: Align(
        alignment: .centerRight,
        child: TapRegion(
          onTapOutside: (_) => _update(() => _foundNote = null),
          child: FloatingPanel(
            key: const Key('found kind'),
            constraints: const BoxConstraints(minHeight: 30),
            padding: const .only(left: WsMetrics.space3),
            child: Row(
              mainAxisSize: .min,
              spacing: WsMetrics.space2,
              children: [
                Icon(
                  note.kind.icon,
                  size: WsMetrics.iconMd,
                  color: ws.textFaint,
                ),
                Flexible(
                  child: Told(
                    said,
                    child: Text(said, style: compactStyle(ws.text)),
                  ),
                ),
                TextButton(
                  onPressed: () {
                    _update(() => _foundNote = null);
                    _fieldMenus.toggle(field, kinds: true);
                  },
                  child: const Text('Change…'),
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }

  Future<BridgeAnswer> _fieldValues(
    String field, {
    bool filled = true,
    String? block,
  }) => _state.read(
    query(
      .rows,
      block: block ?? _block,
      limit: 0,
      field: field,
      filters: [if (filled) BridgeFilter(field: field, matches: .notEmpty)],
    ),
  );

  Future<void> _chooseKind(String id, ShownKind shown) async {
    final field = _database?.fields.byId(id);
    if (field == null) return;
    final (block, region) = (_block, _region);
    try {
      if (!field.found) {
        if (shown == field.shown) return;
        await _dataNow.convert(id, shown);
        if (mounted) unawaited(_read());
        return;
      }
      final empties = field.kind == .file || !shown.converts;
      BridgeAnswer? preview;
      if (shown != field.shown && empties) {
        preview = await _state.turn<BridgeAnswer>(
          () => _fieldValues(id, block: block),
        );
        final filled = preview.count;
        if (!mounted || block != _block) return;
        if (filled > 0) {
          _fieldMenus.close();
          final confirmed = await confirmDanger(
            context,
            title: 'Make “${titled(field.name)}” a ${shown.label}?',
            action: 'Empty and change',
            text: filled == 1
                ? 'It cannot hold the value of 1 row, which goes away.'
                : 'It cannot hold the values of ${grouped(filled)} rows, '
                      'which go away.',
          );
          if (!confirmed || !mounted || block != _block) return;
        }
      }
      final applied = await _state.direct(
        (workspace) => workspace.chooseFoundKind(
          preview: preview?.text,
          table: block,
          field: id,
          kind: shown.kind,
          address: shown.address,
          region: region,
        ),
        (applied) => applied,
      );
      if (mounted) await _readToEnd();
      if (mounted &&
          _block == block &&
          preview != null &&
          applied.action.isEmpty &&
          _database?.fields.byId(id)?.found == true) {
        await _chooseKind(id, shown);
      }
    } on Object catch (error) {
      _state.report('Liquid did not change the kind: $error');
    }
  }

  NewId? _newId(BridgeField field) {
    final fields = _database?.fields;
    if (fields == null || fields.any((field) => field.kind == .id)) return null;
    return NewId(
      fields: fields,
      offer: (prefix) async =>
          (await _state.read(query(.idOffer, block: _block, search: prefix)))
              .idOffer!,
      onAdd: (name, prefix, numbers) async {
        final table = _table;
        await _state.inTurn('Adding IDs…', (write) async {
          Future<BridgeApplied> ask(BridgeMutation change) => write(
            (workspace) => workspace.apply(mutation: change),
            (applied) => applied,
          );
          await ask(
            table.change(
              .addIdField,
              text: name,
              prefix: prefix,
              field: numbers,
            ),
          );
          final preview = await _fieldValues(field.id, block: table.block);
          if (preview.count == 0) {
            await ask(
              table.change(
                .removeField,
                field: field.id,
                named: [preview.text!],
              ),
            ).then((_) {}, onError: (Object error) => _state.refused(error));
          }
        });
        if (mounted) unawaited(_read());
        if (!mounted) return;
        _fieldMenus.close(drop: true);
        if (_sideways.hasClients) _silently(() => _sideways.jumpTo(0));
      },
    );
  }
}

Future<BridgeNewField> _createField(TableWriter table) =>
    table.views.state.direct(
      (workspace) => workspace.addFoundField(table: table.block),
      (_) => null,
    );

void _nameField(TableWriter table, Future<BridgeNewField> adding, String name) {
  String? conflict;
  final state = table.views.state;
  state.pendingValues.send(
    UnsentText(draftAt(table.block), name),
    adding,
    (_) => _createField(table),
    (field) async {
      if (field.name == name) return;
      final id = field.field;
      final change = table.change(
        .renameField,
        field: id,
        text: name,
        named: [id, conflict ?? field.name],
      );
      if ((await table.ask(change, inTurn: true)).action.isNotEmpty) return;
      final database = (await state.read(query(.database, block: table.block)))
          .database;
      final current = database?.fields.byId(id)?.name;
      if (current == null) throw 'The field is gone.';
      if (current == name) return;
      conflict = current;
      throw 'The field is now “$current”.';
    },
  );
}
