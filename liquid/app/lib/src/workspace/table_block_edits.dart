part of 'table_block.dart';

extension _TableBlockEdits on _TableBlockState {
  void _panelOutOfView() {
    if (!_panel.isShowing || _fieldsWriting > 0) return;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted || !_sideways.hasClients) return;
      final position = _sideways.position;
      if (position.pixels <= position.maxScrollExtent - _addWidth) {
        _closePanel();
      }
    });
  }

  void _closePanel() {
    if (_scrollingItself) return;
    if (_panel.isShowing) _panel.hide();
    _fieldMenus.close();
  }

  Future<void> _insertRow(String? after) async {
    try {
      final added = await widget.views.write(
        mutation(
          BridgeMutationKind.addRow,
          page: _page,
          block: _block,
          after: after,
        ),
        const [],
      );
      await _takeFilterValue(added.row);
    } on Object catch (_) {}
  }

  BridgeRow? _rowNamed(String row) {
    final index = _rows.indexWhere((shown) => shown.id == row);
    return index == null ? null : _rows.at(index);
  }

  Future<void> _rowDropped(String row, int rowIndex) async {
    final target = _rows.at(rowIndex);
    final dragged = _rowNamed(row);
    if (target == null || dragged == null || target.id == row) return;
    final grouped = _grouping;
    final value = grouped == null
        ? null
        : cellOf(target, grouped.id) ?? emptyValue;
    final regroup =
        grouped != null &&
        value != null &&
        !sameGroup(cellOf(dragged, grouped.id) ?? emptyValue, value);
    try {
      final after = rowIndex == 0 ? null : await _rows.load(rowIndex - 1);
      final moves = _liveSorts.isEmpty && after?.id != row;
      if (!moves) {
        if (regroup) await _setCell(dragged, grouped, value);
        return;
      }
      await _write(
        mutation(
          BridgeMutationKind.moveRow,
          page: _page,
          block: _block,
          row: row,
          after: after?.id,
          field: regroup ? grouped.id : null,
          cell: regroup ? value : null,
        ),
      );
    } on Object catch (_) {}
  }

  Future<void> _groupDropped(String row, BridgeCell value) async {
    final grouped = _grouping;
    final dragged = _rowNamed(row);
    if (grouped == null || dragged == null) return;
    if (sameGroup(cellOf(dragged, grouped.id) ?? emptyValue, value)) return;
    try {
      await _setCell(dragged, grouped, value);
    } on Object catch (_) {}
  }

  Future<void> _removeRow(String row) => _write(
    mutation(
      BridgeMutationKind.removeRow,
      page: _page,
      block: _block,
      row: row,
    ),
  );

  Future<void> _takeFilterValue(String? row) async {
    for (final filter in _liveFilters) {
      if (filter
          case BridgeFilter(:final field, :final matches, value: final value?)
          when (matches == BridgeMatch.is_ ||
                  matches == BridgeMatch.contains) &&
              (value.kind != BridgeCellKind.checkbox || value.checked)) {
        await widget.views.write(
          mutation(
            BridgeMutationKind.setCell,
            page: _page,
            block: _block,
            row: row,
            field: field,
            cell: value,
          ),
          const [],
        );
      }
    }
  }

  Future<String> _addOption(BridgeField field, String name, int color) async {
    final added = await widget.views.write(
      mutation(
        BridgeMutationKind.addOption,
        page: _page,
        block: _block,
        field: field.id,
        text: name,
        color: color,
      ),
      const [],
    );
    return added.option!;
  }

  Future<void> _addRow() async {
    _rowsWriting++;
    try {
      final added = await widget.views.write(
        mutation(
          BridgeMutationKind.addRow,
          page: _page,
          block: _block,
          last: true,
        ),
        const [],
      );
      _rowAdded = true;
      await _takeFilterValue(added.row);
    } on Object catch (_) {
    } finally {
      _rowsWriting--;
      _readsAtRowAdd = _reads;
      if (_rowAdded && _rowsWriting == 0 && mounted) unawaited(_read());
    }
  }

  void _togglePanel() {
    if (_panel.isShowing) return _panel.hide();
    _panelRequest = widget.views.beginRequest();
    _fieldMenus.close();
    _panelOpened++;
    final box = _plusKey.currentContext?.findRenderObject();
    _update(
      () => _panelAt = box is RenderBox
          ? box.localToGlobal(Offset.zero) & box.size
          : null,
    );
    _panel.show();
  }

  void _menusChanged() {
    if (mounted) _update(() {});
  }

  Future<void> _addField(String name, BridgeFieldKind kind) async {
    final opened = _panelOpened;
    final BridgeApplied added;
    _fieldsWriting++;
    try {
      added = await _addFieldWrite(name, kind);
    } finally {
      _fieldsWriting--;
      if (mounted && _panel.isShowing) _update(() {});
    }
    if (!mounted) return;
    if (opened == _panelOpened) _panel.hide();
    if (_database?.fields.any((field) => field.id == added.field) ?? false) {
      _update(() => _toLastField = true);
    } else {
      _fieldAdded = added.field;
      _readsAtFieldAdd = _reads;
      unawaited(_read());
    }
  }
}
