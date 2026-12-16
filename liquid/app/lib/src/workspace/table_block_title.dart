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

  void _left() {
    if (_nameFocus.hasFocus) return;
    _name.write();
    if (widget.views.pending(widget.view.id) > 0) return;
    _name.show(widget.view.title);
  }

  void _openTable() => _state.openTable(_block);

  Future<({bool isLast, List<BridgeDependent> dependents})> _lastView() async {
    final shown = await _state.read(
      query(BridgeQueryKind.tableViews, block: _block, limit: 2),
    );
    if (shown.count > 1) {
      return (isLast: false, dependents: const <BridgeDependent>[]);
    }
    final dependents = await _state.read(
      query(BridgeQueryKind.tableDependents, block: _block),
    );
    return (isLast: true, dependents: dependents.dependents);
  }

  Future<void> _deleteView() async {
    final view = widget.view.title.isEmpty ? untitled : widget.view.title;
    final chosen = await showDialog<LastView>(
      context: context,
      builder: (_) => LoadedDialog(
        state: _state,
        title: 'Delete the View “$view”?',
        load: _lastView(),
        builder: (context, last) => !last.isLast
            ? ActionDialog(
                title: 'Delete the View “$view”?',
                cancelled: false,
                actions: [
                  DangerButton(
                    label: 'Delete View',
                    onPressed: () => Navigator.of(context).pop(LastView.view),
                  ),
                ],
                children: const [],
              )
            : LastViewDialog(
                name: _database?.name ?? '',
                rows: _rows.allRows ?? _rows.count ?? 0,
                dependents: last.dependents,
              ),
      ),
    );
    if (!mounted || chosen == null) return;
    unawaited(
      _write(
        chosen == LastView.table
            ? mutation(BridgeMutationKind.deleteTable, block: _block)
            : mutation(
                BridgeMutationKind.removeView,
                page: _page,
                view: widget.view.id,
              ),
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
      label: 'Change Table…',
      onTap: () => unawaited(_changeSource()),
    ),
    const MenuDivider(),
    MenuRow(
      icon: LucideIcons.trash,
      label: 'Delete View…',
      danger: true,
      onTap: () => unawaited(_deleteView()),
    ),
  ];

  void _duplicate() {
    final name = _database?.name ?? widget.view.title;
    unawaited(
      _write(
        mutation(
          BridgeMutationKind.duplicateTable,
          page: _page,
          after: widget.view.id,
          block: _block,
          text: '${name.isEmpty ? untitled : name} copy',
          tabs: widget.view.tabs,
        ),
      ),
    );
  }

  Future<void> _changeSource() async {
    final table = await pickSourceTable(context, _state, _block);
    if (table == null || !mounted || table.id == _block) return;
    unawaited(
      _write(
        mutation(
          BridgeMutationKind.setViewTable,
          page: _page,
          view: widget.view.id,
          block: table.id,
        ),
      ),
    );
  }

  Future<void> _copy() async {
    final name = _database?.name ?? widget.view.title;
    final text = name.isEmpty ? untitled : name;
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
        tabs: widget.view.tabs,
      );
    } on Object catch (error) {
      _state.report('Liquid could not copy the View: $error');
    }
  }

  Future<void> _pasteAsView(CopiedView copied) async {
    widget.views.pastedCopy.value = null;
    try {
      await widget.views.write(
        mutation(
          BridgeMutationKind.addTableView,
          page: _page,
          after: widget.view.id,
          block: copied.table,
          text: copied.title,
          tabs: copied.tabs,
        ),
        const [],
      );
      await widget.views.write(
        mutation(BridgeMutationKind.deleteTable, block: _block),
        const [],
      );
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
        padding: const EdgeInsets.only(top: WsMetrics.space2),
        child: Align(
          alignment: Alignment.centerLeft,
          child: Container(
            height: 30,
            padding: const EdgeInsets.only(left: WsMetrics.space3),
            decoration: BoxDecoration(
              color: ws.surface,
              border: Border.all(color: ws.border),
              borderRadius: BorderRadius.circular(WsMetrics.radiusLg),
              boxShadow: ws.shadow,
            ),
            child: Row(
              mainAxisSize: MainAxisSize.min,
              children: [
                Text(
                  'Pasted as a copy',
                  style: TextStyle(
                    fontSize: WsMetrics.fsCompact,
                    color: ws.textMuted,
                  ),
                ),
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

  Widget _titleLine(BridgeDatabase? database) {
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
                tables.where((table) => table.id == _block).firstOrNull?.icon ??
                    '',
                fallback: LucideIcons.table,
                size: 16,
                color: ws.textFaint,
              ),
            ),
            const SizedBox(width: WsMetrics.space3),
            Expanded(
              child: BlockTitleField(
                controller: _name.controller,
                focusNode: _nameFocus,
                selectAllOnFocus: false,
              ),
            ),
            if (database != null) ...[
              const SizedBox(width: WsMetrics.space3),
              Flexible(
                child: Align(
                  alignment: Alignment.centerRight,
                  child: Row(
                    mainAxisSize: MainAxisSize.min,
                    spacing: WsMetrics.space3,
                    children: [
                      ValueListenableBuilder(
                        valueListenable: _state.tables,
                        builder: (context, tables, _) =>
                            tables.any(
                              (table) => table.id == _block && table.protected,
                            )
                            ? const ProtectedMark()
                            : const SizedBox.shrink(),
                      ),
                      if (_tab.layout == BridgeLayout.calendar) _spanControl(),
                      Flexible(
                        child: TableNote(
                          name: database.name,
                          onOpen: _openTable,
                        ),
                      ),
                    ],
                  ),
                ),
              ),
            ],
            MoreMenu(
              key: const Key('view actions'),
              visible: _hovered || touchFirst,
              plain: [
                if (BlockMenuScope.maybeOf(context) case final scope?)
                  (LucideIcons.layoutGrid, 'Arrange', scope.arrange),
              ],
              items: [
                (LucideIcons.copy, 'Duplicate', _duplicate),
                (LucideIcons.clipboardCopy, 'Copy', () => unawaited(_copy())),
                (
                  LucideIcons.arrowLeftRight,
                  'Change Table…',
                  () => unawaited(_changeSource()),
                ),
                (LucideIcons.trash, 'Delete View…', _deleteView),
              ],
            ),
          ],
        ),
      ),
    );
  }
}
