part of 'table_block.dart';

extension _TableBlockTitle on _TableBlockState {
  void _leave() {
    final views = widget.views;
    final at = views.indexOf(widget.view.id);
    final next = at == null ? null : views.textFrom(at + 1, 1);
    if (next != null) {
      views.moveCaret(Caret(next.id, 0));
    } else {
      _cells.cellsFocus.unfocus();
    }
  }

  void _openTable() => _state.openTable(_block);

  Future<({bool isLast, List<BridgeDependent> dependents})> _lastView() async {
    final shown = await _state.read(
      query(.tableViews, block: _block, limit: 2),
    );
    if (shown.count > 1) {
      return (isLast: false, dependents: const <BridgeDependent>[]);
    }
    final dependents = await _state.read(
      query(.tableDependents, block: _block),
    );
    return (isLast: true, dependents: dependents.dependents);
  }

  Future<void> _deleteView() async {
    if (_overTables || _tableDeleted) {
      return widget.views.removeBlock(widget.view);
    }
    final view = titled(widget.view.title);
    final chosen = await showDialog<LastView>(
      context: context,
      builder: (_) => LoadedDialog(
        onError: _state.readFailed,
        title: 'Delete the View “$view”?',
        load: _lastView(),
        settle: (last) => last.isLast ? null : LastView.view,
        builder: (context, last) => LastViewDialog(
          name: _database?.name ?? '',
          rows: _rows.allRows ?? _rows.count ?? 0,
          dependents: last.dependents,
        ),
      ),
    );
    if (!mounted || chosen == null) return;
    unawaited(
      _write(
        chosen == .table
            ? mutation(.deleteTable, block: _block)
            : mutation(.removeView, page: _page, view: widget.view.id),
      ),
    );
  }

  List<MenuEntry> _viewRows() => [
    MenuRow(icon: LucideIcons.copy, label: 'Duplicate', onTap: _duplicate),
    MenuRow(
      icon: LucideIcons.clipboardCopy,
      label: 'Copy',
      onTap: () => unawaited(_copy()),
    ),
    MenuRow(
      icon: LucideIcons.arrowLeftRight,
      label: 'Tables…',
      onTap: () => unawaited(_chooseTables()),
    ),
    if (_importInto != null)
      MenuRow(
        icon: LucideIcons.upload,
        label: 'Import rows…',
        onTap: _importRows,
      ),
    MenuRow(icon: LucideIcons.download, label: 'Export…', onTap: _export),
    const MenuDivider(),
    MenuRow(
      icon: LucideIcons.trash,
      label: 'Delete View…',
      danger: true,
      onTap: () => unawaited(_deleteView()),
    ),
  ];

  BridgeTable? get _importInto =>
      _overTables ? null : _state.tables.value.byId(_block);

  void _importRows() {
    if (_importInto case final table?) {
      unawaited(pickRows(context, _state, table));
    }
  }

  void _export() {
    final name = titled(_database?.name ?? widget.view.title);
    unawaited(
      exportTable(
        context,
        _state,
        name: name,
        table: _overTables ? null : _block,
        view: () async {
          final fields = _fields;
          final rows = await _rows.ids(0, _rows.count ?? 0);
          return (
            name: titled(_tab.name),
            cells: BridgeNamedRange(
              range: _rangeOver(rows, fields),
              names: [for (final field in fields) field.name],
            ),
          );
        },
      ),
    );
  }

  void _duplicate() {
    if (_overTables) {
      return unawaited(widget.views.duplicateBlock(widget.view));
    }
    final name = _database?.name ?? widget.view.title;
    unawaited(
      _write(
        mutation(
          .duplicateTable,
          page: _page,
          after: widget.view.id,
          block: _block,
          text: '${titled(name)} copy',
          tabs: _tabs,
        ),
      ),
    );
  }

  Future<void> _copy() async {
    if (_overTables) return widget.views.copyBlock(widget.view);
    final name = _database?.name ?? widget.view.title;
    final text = titled(name);
    _state.copiedView = null;
    _state.copiedBlock = null;
    try {
      await writeClipboard(text);
      final written = await readClipboard();
      _state.copiedView = (
        text: text,
        change: written.change,
        table: _block,
        title: widget.view.title,
        tabs: _tabs,
      );
    } on Object catch (error) {
      _state.report('Liquid could not copy the View: $error');
    }
  }

  Future<void> _pasteAsView(CopiedView copied) async {
    widget.views.pastedCopy.value = null;
    try {
      await _table.write(
        mutation(
          .addTableView,
          page: _page,
          after: widget.view.id,
          block: copied.table,
          text: copied.title,
          tabs: copied.tabs,
        ),
      );
      await _table.write(mutation(.deleteTable, block: _block));
    } on Object {
      return;
    }
  }

  Widget _pastedChip() => ValueListenableBuilder(
    valueListenable: widget.views.pastedCopy,
    builder: (context, pasted, _) {
      if (pasted == null || pasted.view != widget.view.id) {
        return const SizedBox.shrink();
      }
      final ws = context.ws;
      return Padding(
        padding: const .only(top: WsMetrics.space2),
        child: Align(
          alignment: .centerLeft,
          child: FloatingPanel(
            constraints: const .tightFor(height: 30),
            padding: const .only(left: WsMetrics.space3),
            child: Row(
              mainAxisSize: .min,
              children: [
                Text('Pasted as a copy', style: compactStyle(ws.textMuted)),
                const SizedBox(width: WsMetrics.space2),
                TextButton(
                  onPressed: () => unawaited(_pasteAsView(pasted.copied)),
                  child: const Text('Paste as View'),
                ),
                LiquidIconButton(
                  icon: LucideIcons.x,
                  tooltip: 'Close',
                  onPressed: () => widget.views.pastedCopy.value = null,
                ),
              ],
            ),
          ),
        ),
      );
    },
  );

  Widget _titleLine(BridgeDatabase? database) => LayoutBuilder(
    builder: (context, constraints) =>
        _titleRow(database, constraints.maxWidth),
  );

  Widget _titleRow(BridgeDatabase? database, double width) {
    final ws = context.ws;
    return MouseRegion(
      onEnter: (_) => _update(() => _hovered = true),
      onExit: (_) => _update(() => _hovered = false),
      child: SizedBox(
        height: 32,
        child: Row(
          children: [
            ValueListenableBuilder(
              valueListenable: _state.tables,
              builder: (context, tables, _) => PageIcon(
                tables.byId(_block)?.icon ?? '',
                fallback: LucideIcons.table,
                size: 16,
                color: ws.textFaint,
              ),
            ),
            const SizedBox(width: WsMetrics.space3),
            Expanded(
              child: BlockTitleField(
                controller: name.controller,
                focusNode: nameFocus,
                selectAllOnFocus: false,
              ),
            ),
            if (database != null) ...[
              const SizedBox(width: WsMetrics.space3),
              ConstrainedBox(
                constraints: BoxConstraints(maxWidth: width * 0.75),
                child: Row(
                  mainAxisSize: .min,
                  spacing: WsMetrics.space3,
                  children: [
                    ValueListenableBuilder(
                      valueListenable: _state.tables,
                      builder: (context, tables, _) =>
                          tables.any(
                            (table) =>
                                !_overTables &&
                                table.id == _block &&
                                table.protected,
                          )
                          ? const ProtectedMark()
                          : const SizedBox.shrink(),
                    ),
                    if (_tab.layout == .calendar) _spanControl(),
                    Flexible(
                      child: _modelLine(
                        database,
                        ConstrainedBox(
                          constraints: BoxConstraints(maxWidth: width * 0.4),
                          child: switch (_joined) {
                            final joined? => TableNote.joined(
                              joined: [
                                for (final table in joined.tables) table.name,
                              ],
                              onOpen: () => unawaited(_chooseTables()),
                            ),
                            null => TableNote(
                              name: database.name,
                              onOpen: _openTable,
                            ),
                          },
                        ),
                      ),
                    ),
                  ],
                ),
              ),
            ],
            MoreMenu(
              key: const Key('view actions'),
              visible: _hovered || touchFirst,
              setting: _overTables || database == null
                  ? null
                  : () => pageTemplateSetting(
                      context,
                      _state,
                      _block,
                      template: database.pageTemplate,
                    ),
              plain: [
                if (BlockMenuScope.maybeOf(context) case final scope?)
                  (LucideIcons.layoutGrid, 'Arrange', scope.arrange),
              ],
              items: [
                (LucideIcons.copy, 'Duplicate', _duplicate),
                (LucideIcons.clipboardCopy, 'Copy', () => unawaited(_copy())),
                (
                  LucideIcons.arrowLeftRight,
                  'Tables…',
                  () => unawaited(_chooseTables()),
                ),
                if (_importInto != null)
                  (LucideIcons.upload, 'Import rows…', _importRows),
                (LucideIcons.download, 'Export…', _export),
                (LucideIcons.trash, 'Delete View…', _deleteView),
              ],
            ),
          ],
        ),
      ),
    );
  }
}
