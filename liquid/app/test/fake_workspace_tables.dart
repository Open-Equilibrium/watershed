part of 'fake_workspace.dart';

BridgeRow _withCell(BridgeRow row, String field, BridgeCell cell) => BridgeRow(
  id: row.id,
  cells: [
    for (final kept in row.cells)
      if (kept.field != field) kept,
    if (cell.kind != .empty) BridgeFieldCell(field: field, value: cell),
  ],
  computed: row.computed,
  marks: [
    for (final mark in row.marks)
      if (mark.field != field) mark,
  ],
  outside: row.outside,
);

extension _FakeTables on FakeWorkspace {
  BridgeApplied? _tablesMutation(BridgeMutation mutation) {
    switch (mutation.kind) {
      case .protectTable || .unprotectTable:
        final at = tables.indexWhere((table) => table.id == mutation.block);
        tables[at] = BridgeTable(
          id: tables[at].id,
          area: tables[at].area,
          name: tables[at].name,
          icon: tables[at].icon,
          protected: mutation.kind == .protectTable,
          template: tables[at].template,
        );
        _tablesChanged();
        return _done();
      case .setTableIcon:
        final at = tables.indexWhere((table) => table.id == mutation.block);
        tables[at] = BridgeTable(
          id: tables[at].id,
          area: tables[at].area,
          name: tables[at].name,
          icon: mutation.text!,
          protected: tables[at].protected,
          template: tables[at].template,
        );
        _tablesChanged();
        return _done();
      case .addTab ||
          .renameTab ||
          .setTabLayout ||
          .setTabGroup ||
          .setTabDate ||
          .setTabCards ||
          .setTabWeek ||
          .setTabGroupUnit ||
          .setTabSort ||
          .setTabFilter ||
          .setTabFolded ||
          .setTabTotal ||
          .moveTab ||
          .removeTab:
        final page = views[mutation.page]!;
        final at = page.indexWhere((view) => view.id == mutation.view);
        if (at < 0) throw 'not found';
        final shown = page[at];
        final tabs = [...shown.tabs];
        final index = tabs.indexWhere((tab) => tab.id == mutation.tab);
        String? created;
        if (mutation.kind == .addTab) {
          final tab = withTabId(mutation.tabs.first, created = _id());
          _insertAfter(tabs, tab, mutation.after, idOf: (tab) => tab.id);
        } else if (index < 0) {
          throw 'not found';
        } else if (mutation.kind == .removeTab) {
          if (tabs.length == 1) throw 'not allowed';
          tabs.removeAt(index);
        } else if (mutation.kind == .moveTab) {
          final moved = tabs.removeAt(index);
          _insertAfter(tabs, moved, mutation.after, idOf: (tab) => tab.id);
        } else {
          final tab = tabs[index];
          tabs[index] = changedTab(
            tab,
            name: mutation.kind == .renameTab ? mutation.text : null,
            layout: mutation.kind == .setTabLayout ? mutation.layout : null,
            group: mutation.kind == .setTabGroup ? (mutation.field,) : null,
            date: mutation.kind == .setTabDate ? (mutation.field,) : null,
            week: mutation.kind == .setTabWeek ? mutation.on_ : null,
            cards: mutation.kind == .setTabCards
                ? (mutation.cardFields,)
                : null,
            groupUnit: mutation.kind == .setTabGroupUnit
                ? (mutation.groupUnit,)
                : null,
            sorts: mutation.kind == .setTabSort ? mutation.sorts : null,
            filters: mutation.kind == .setTabFilter
                ? [
                    for (final filter in mutation.filters)
                      _numbered(shown.block, filter),
                  ]
                : null,
            folded: mutation.kind == .setTabFolded
                ? mutation.tabs.first.folded
                : null,
            totals: mutation.kind == .setTabTotal
                ? [
                    for (final total in tab.totals)
                      if (total.field != mutation.field) total,
                    if (mutation.total case final total?)
                      BridgeFieldTotal(
                        field: mutation.field!,
                        total: total,
                        formula: mutation.text,
                      ),
                  ]
                : null,
          );
        }
        page[at] = _withView(shown, tabs: tabs);
        _viewsChanged(mutation.page);
        return _done(tab: created);
      case .addRow:
        final table = rows[mutation.block]!;
        if (mutation.after case final after?
            when !table.any((row) => row.id == after)) {
          throw 'not found';
        }
        final row = BridgeRow(id: _id(), cells: const [], computed: const []);
        _insertAfter(
          table,
          row,
          mutation.after,
          last: mutation.last,
          idOf: (row) => row.id,
        );
        _changed(_tableResource(mutation.block));
        return _done(row: row.id);
      case .moveRow:
        final table = rows[mutation.block]!;
        final at = table.indexWhere((row) => row.id == mutation.row);
        if (at < 0) throw 'not found';
        if (mutation.cell != null) _regroup(mutation);
        final moved = table.removeAt(at);
        _insertAfter(
          table,
          moved,
          mutation.after,
          last: mutation.last,
          idOf: (row) => row.id,
        );
        _changed(_tableResource(mutation.block));
        return _done();
      case .removeRow:
        final table = rows[mutation.block]!;
        final at = table.indexWhere((row) => row.id == mutation.row);
        if (at < 0) throw 'not found';
        table.removeAt(at);
        _changed(_tableResource(mutation.block));
        return _done();
      case .addField:
        final database = databases[mutation.block]!;
        final fields = [...database.fields];
        if (mutation.after case final after?
            when !fields.any((field) => field.id == after)) {
          throw 'not found';
        }
        final field = BridgeField(
          id: _id(),
          name: mutation.text!,
          kind: mutation.fieldKind!,
          options: const [],
          formula: '',
          several: mutation.fieldKind == .link,
        );
        _insertAfter(
          fields,
          field,
          mutation.after,
          last: mutation.last,
          idOf: (field) => field.id,
        );
        _setFields(mutation.block, fields);
        _changed(_tableResource(mutation.block));
        return _done(field: field.id);
      case .addIdField:
        final prefix = _freePrefix(mutation);
        final field = BridgeField(
          id: _id(),
          name: mutation.text!,
          kind: .id,
          options: const [],
          formula: '',
          prefix: prefix,
        );
        final fields = databases[mutation.block]!.fields;
        _setFields(mutation.block, [field, ...fields]);
        rows[mutation.block!] = [
          for (final (at, row) in rows[mutation.block]!.indexed)
            _withCell(row, field.id, idCell(prefix, at + 1)),
        ];
        _changed(_tableResource(mutation.block));
        return _done(field: field.id);
      case .setPrefix:
        final prefix = _freePrefix(mutation);
        final fields = databases[mutation.block]!.fields;
        _setFields(mutation.block, [
          for (final known in fields)
            known.id == mutation.field
                ? changedField(known, prefix: prefix)
                : known,
        ]);
        _changed(_tableResource(mutation.block));
        return _done();
      case .setCell || .setFirstCell:
        final table = rows[mutation.block]!;
        final at = table.indexWhere((row) => row.id == mutation.row);
        if (at < 0) throw 'not found';
        final cell = mutation.cell!;
        if (mutation.kind == .setFirstCell) {
          _setFields(mutation.block, [
            for (final known in databases[mutation.block]!.fields)
              known.id == mutation.field
                  ? changedField(known, kind: mutation.fieldKind)
                  : known,
          ]);
        }
        final stored = table[at].cells
            .where((kept) => kept.field == mutation.field)
            .firstOrNull
            ?.value;
        if (table[at].marks.every((mark) => mark.field != mutation.field) &&
            (cell.kind == .empty ? stored == null : stored == cell)) {
          throw 'the write changes nothing';
        }
        table[at] = _withCell(table[at], mutation.field!, cell);
        _changed(_tableResource(mutation.block));
        return _done();
      case .changeValues:
        _changeAt(
          mutation.block!,
          mutation.row!,
          mutation.field!,
          mutation.cell,
          mutation.from,
        );
        _changed(_tableResource(mutation.block));
        return _done();
      case .setFieldSeveral:
        _setSeveral(mutation);
        _changed(_tableResource(mutation.block));
        return _done();
      case .linkRow:
        final table = rows[mutation.block]!;
        final at = table.indexWhere((row) => row.id == mutation.row);
        if (at < 0) throw 'not found';
        final field = _fieldNow(mutation.block, mutation.field);
        final others = [
          if (field.several || !mutation.on_)
            for (final cell in table[at].cells)
              if (cell.field == mutation.field)
                for (final link in cell.value.links)
                  if (link.id != mutation.link) link,
        ];
        final linked = rows[field.link]!.firstWhere(
          (row) => row.id == mutation.link,
        );
        final name = _titleOfRow(field.link!, linked.id);
        table[at] = _withCell(
          table[at],
          mutation.field!,
          BridgeCell(
            kind: .links,
            number: 0,
            checked: false,
            files: const [],
            links: [
              ...others,
              if (mutation.on_)
                BridgeLinkedRow(
                  id: mutation.link!,
                  name: name,
                  shownId: _shownId(linked),
                ),
            ],
          ),
        );
        _changed(_tableResource(mutation.block));
        return _done();
      case .setOption:
        final database = databases[mutation.block]!;
        _setFields(mutation.block, [
          for (final field in database.fields)
            field.id == mutation.field
                ? changedField(
                    field,
                    options: [
                      for (final option in field.options)
                        option.id == mutation.option
                            ? BridgeOption(
                                id: option.id,
                                name: mutation.text!,
                                color: mutation.color,
                              )
                            : option,
                    ],
                  )
                : field,
        ]);
        _changed(_tableResource(mutation.block));
        return _done();
      case .removeOption:
        final table = rows[mutation.block]!;
        _setFields(mutation.block, [
          for (final field in databases[mutation.block]!.fields)
            field.id == mutation.field
                ? changedField(
                    field,
                    options: [
                      for (final option in field.options)
                        if (option.id != mutation.option) option,
                    ],
                  )
                : field,
        ]);
        for (var at = 0; at < table.length; at++) {
          table[at] = BridgeRow(
            id: table[at].id,
            cells: [
              for (final kept in table[at].cells)
                ?_withoutOption(kept, mutation.field!, mutation.option!),
            ],
            computed: table[at].computed,
          );
        }
        _changed(_tableResource(mutation.block));
        return _done();
      case .addOption:
        final database = databases[mutation.block]!;
        final option = BridgeOption(
          id: _id(),
          name: mutation.text!,
          color: mutation.color,
        );
        _setFields(mutation.block, [
          for (final field in database.fields)
            field.id == mutation.field
                ? changedField(field, options: [...field.options, option])
                : field,
        ]);
        _changed(_tableResource(mutation.block));
        return _done(option: option.id);
      case .setFieldKind:
        _setFields(mutation.block, [
          for (final known in databases[mutation.block]!.fields)
            known.id == mutation.field
                ? changedField(
                    known,
                    kind: mutation.fieldKind,
                    several: mutation.on_,
                  )
                : known,
        ]);
        _changed(_tableResource(mutation.block));
        return _done();
      case .setFieldFormat:
        _setFields(mutation.block, [
          for (final known in databases[mutation.block]!.fields)
            known.id == mutation.field
                ? changedField(known, format: mutation.format)
                : known,
        ]);
        _changed(_tableResource(mutation.block));
        return _done();
      case .setFieldFormula:
        final database = databases[mutation.block]!;
        final at = database.fields.indexWhere(
          (field) => field.id == mutation.field,
        );
        if (at < 0) throw 'not found';
        final field = database.fields[at];
        if (field.kind != .formula) {
          throw 'the value is not of its kind or not valid';
        }
        _setFields(mutation.block, [
          for (final known in database.fields)
            known.id == field.id
                ? changedField(field, formula: mutation.text!)
                : known,
        ]);
        _changed(_tableResource(mutation.block));
        return _done();
      case .renameField || .removeField:
        final database = databases[mutation.block]!;
        if (!database.fields.any((field) => field.id == mutation.field)) {
          throw 'not found';
        }
        final rename = mutation.kind == .renameField;
        _setFields(mutation.block, [
          for (final field in database.fields)
            if (field.id != mutation.field)
              field
            else if (rename)
              changedField(field, name: mutation.text!),
        ]);
        if (!rename) {
          rows[mutation.block!] = [
            for (final row in rows[mutation.block]!)
              BridgeRow(
                id: row.id,
                cells: [
                  for (final cell in row.cells)
                    if (cell.field != mutation.field) cell,
                ],
                computed: row.computed,
              ),
          ];
        }
        _changed(_tableResource(mutation.block));
        return _done();
      case .renameDatabase:
        final database = databases[mutation.block]!;
        databases[mutation.block!] = BridgeDatabase(
          name: mutation.text!,
          fields: database.fields,
        );
        _renameTable(mutation.block!, mutation.text!);
        _changed(_tableResource(mutation.block));
        return _done();
      case .addDatabaseBlock:
        final layout = mutation.layout;
        final extra = switch (layout) {
          .table => null,
          .board => BridgeField(
            id: _id(),
            name: 'Status',
            kind: .select,
            options: [
              for (final (color, name) in [
                'Not started',
                'In progress',
                'Done',
              ].indexed)
                BridgeOption(id: _id(), name: name, color: color),
            ],
            formula: '',
          ),
          .calendar => BridgeField(
            id: _id(),
            name: 'Date',
            kind: .date,
            options: const [],
            formula: '',
          ),
        };
        final view = _newView(
          .database,
          id: mutation.id,
          title: mutation.text!,
          tabs: [
            tabOf(
              layout,
              id: _id(),
              group: layout == .board ? extra?.id : null,
              date: layout == .calendar ? extra?.id : null,
            ),
          ],
        );
        _newTable(view.block, _areaOf(mutation.page!), mutation.text!);
        databases[view.block] = BridgeDatabase(
          name: mutation.text!,
          fields: [
            BridgeField(
              id: _id(),
              name: 'Name',
              kind: .text,
              options: const [],
              formula: '',
            ),
            ?extra,
          ],
        );
        rows[view.block] = [];
        return _placeView(mutation, view);
      case .duplicateTable:
        final source = databases[mutation.block] ?? (throw 'not found');
        final view = _newView(
          .database,
          title: mutation.text!,
          id: mutation.id,
          tabs: [for (final tab in mutation.tabs) withTabId(tab, _id())],
        );
        _newTable(view.block, _areaOf(mutation.page!), mutation.text!);
        databases[view.block] = BridgeDatabase(
          name: mutation.text!,
          fields: source.fields,
        );
        rows[view.block] = [...rows[mutation.block]!];
        return _placeView(mutation, view);
      case .createTable:
        final table = _idOr(mutation.id);
        _newTable(table, mutation.area!, mutation.text!);
        databases[table] = BridgeDatabase(
          name: mutation.text!,
          fields: [
            BridgeField(
              id: _id(),
              name: 'Name',
              kind: .text,
              options: const [],
              formula: '',
            ),
          ],
        );
        rows[table] = [];
        return _done(block: table);
      case .addAppView:
        if (!apps.any((app) => app.id == mutation.block)) throw 'not found';
        return _placeView(
          mutation,
          BridgeView(
            id: _id(),
            block: mutation.block!,
            title: mutation.text!,
            kind: .app,
            tabs: const [],
          ),
        );
      case .addTableView:
        if (!tables.any((table) => table.id == mutation.block)) {
          throw 'not found';
        }
        return _placeView(
          mutation,
          BridgeView(
            id: _id(),
            block: mutation.block!,
            title: mutation.text!,
            kind: .database,
            tabs: mutation.tabs.isEmpty
                ? [tabOf(.table, id: _id())]
                : [for (final tab in mutation.tabs) withTabId(tab, _id())],
          ),
        );
      case .deleteTable:
        if (!tables.any((table) => table.id == mutation.block)) {
          throw 'not found';
        }
        tables.removeWhere((table) => table.id == mutation.block);
        databases.remove(mutation.block);
        for (final MapEntry(key: page, value: shown) in views.entries) {
          final before = shown.length;
          shown.removeWhere(
            (view) => view.kind == .database && view.block == mutation.block,
          );
          if (shown.length != before) _viewsChanged(page);
        }
        _tablesChanged();
        _changed(_tableResource(mutation.block));
        return _done();
      default:
        return null;
    }
  }

  void _tablesChanged() => _changed(const BridgeResource(kind: .tables));

  void _setFields(String? block, List<BridgeField> fields) =>
      databases[block!] = BridgeDatabase(
        name: databases[block]!.name,
        fields: fields,
      );

  void _newTable(String id, String area, String name) {
    tables.add(
      BridgeTable(id: id, area: area, name: name, icon: '', protected: false),
    );
    _tablesChanged();
  }

  void _renameTable(String id, String name) {
    final at = tables.indexWhere((table) => table.id == id);
    if (at < 0) return;
    tables[at] = BridgeTable(
      id: id,
      area: tables[at].area,
      name: name,
      icon: tables[at].icon,
      protected: tables[at].protected,
      template: tables[at].template,
    );
    final database = databases[id];
    if (database != null) {
      databases[id] = BridgeDatabase(name: name, fields: database.fields);
    }
    _tablesChanged();
  }

  List<BridgeShown> shownIn(String table) => [
    for (final MapEntry(key: page, value: shown) in views.entries)
      for (final view in shown)
        if (view.kind == .database && view.block == table)
          BridgeShown(
            page: page,
            view: view.id,
            title: view.title,
            tabs: view.tabs,
          ),
  ];

  BridgeResource _tableResource(String? block) =>
      BridgeResource(kind: .table, block: block);
}

BridgeTab tabOf(
  BridgeLayout layout, {
  String id = '',
  String? name,
  String? group,
  String? date,
  List<BridgeSort> sorts = const [],
  List<BridgeFilter> filters = const [],
}) => BridgeTab(
  id: id,
  name:
      name ??
      switch (layout) {
        .table => 'Table',
        .board => 'Board',
        .calendar => 'Calendar',
      },
  layout: layout,
  group: group,
  date: date,
  week: false,
  sorts: sorts,
  filters: filters,
  folded: const [],
  totals: const [],
);

BridgeTab withTabId(BridgeTab tab, String id) => changedTab(tab, id: id);

BridgeField changedField(
  BridgeField field, {
  String? name,
  BridgeFieldKind? kind,
  List<BridgeOption>? options,
  String? formula,
  BridgeNumberFormat? format,
  String? prefix,
  bool? several,
}) => BridgeField(
  id: field.id,
  name: name ?? field.name,
  kind: kind ?? field.kind,
  options: options ?? field.options,
  formula: formula ?? field.formula,
  format: format ?? field.format,
  link: field.link,
  prefix: prefix ?? field.prefix,
  several: several ?? field.several,
);

BridgeCell idCell(String prefix, int number, {bool shared = false}) =>
    BridgeCell(
      kind: .id,
      text: '$prefix-${number == 0 ? '…' : number}',
      number: number.toDouble(),
      checked: false,
      files: const [],
      links: const [],
      shared: shared,
    );

void _insertAfter<T>(
  List<T> list,
  T item,
  String? after, {
  bool last = false,
  required String Function(T) idOf,
}) => list.insert(
  last
      ? list.length
      : after == null
      ? 0
      : list.indexWhere((known) => idOf(known) == after) + 1,
  item,
);

BridgeTab changedTab(
  BridgeTab tab, {
  String? id,
  String? name,
  BridgeLayout? layout,
  (String?,)? group,
  (String?,)? date,
  List<BridgeSort>? sorts,
  List<BridgeFilter>? filters,
  bool? week,
  (List<String>?,)? cards,
  (BridgeGroupUnit?,)? groupUnit,
  List<BridgeCell>? folded,
  List<BridgeFieldTotal>? totals,
}) => BridgeTab(
  id: id ?? tab.id,
  name: name ?? tab.name,
  layout: layout ?? tab.layout,
  group: group == null ? tab.group : group.$1,
  date: date == null ? tab.date : date.$1,
  week: week ?? tab.week,
  cards: cards == null ? tab.cards : cards.$1,
  groupUnit: groupUnit == null ? tab.groupUnit : groupUnit.$1,
  sorts: sorts ?? tab.sorts,
  filters: filters ?? tab.filters,
  folded: folded ?? tab.folded,
  totals: totals ?? tab.totals,
);
