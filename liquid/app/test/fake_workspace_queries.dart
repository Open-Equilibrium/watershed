part of 'fake_workspace.dart';

extension _FakeQueries on FakeWorkspace {
  BridgeComputed _total(List<BridgeRow> rows, BridgeFieldTotal total) {
    if (total.total == .formula) {
      return BridgeComputed(
        field: total.field,
        value: computed[total.formula] ?? '',
        kind: .text,
        number: 0,
      );
    }
    const counts = {BridgeTotal.count, BridgeTotal.empty, BridgeTotal.filled};
    if (_mixed.contains(total.field) && !counts.contains(total.total)) {
      return BridgeComputed(
        field: total.field,
        value: '',
        kind: .blank,
        number: 0,
      );
    }
    final cells = [
      for (final row in rows)
        row.cells.where((cell) => cell.field == total.field).firstOrNull?.value,
    ];
    final numbers = [
      for (final cell in cells)
        if (cell?.kind == .number) cell!.number,
    ];
    final filled = cells.where((cell) => cell != null).length;
    final number = switch (total.total) {
      .count => rows.length.toDouble(),
      .empty => (rows.length - filled).toDouble(),
      .filled => filled.toDouble(),
      .sum => numbers.fold(0.0, (sum, n) => sum + n),
      .average => numbers.fold(0.0, (sum, n) => sum + n) / numbers.length,
      .min => numbers.reduce((a, b) => a < b ? a : b),
      .max => numbers.reduce((a, b) => a > b ? a : b),
      .formula => 0.0,
    };
    return BridgeComputed(
      field: total.field,
      value: '$number',
      kind: .number,
      number: number,
    );
  }

  BridgeAnswer _answer(BridgeQuery query) {
    List<T> window<T>(List<T> all) =>
        all.skip(query.start).take(query.limit).toList();
    BridgeAnswer answer({
      List<BridgeArea> areas = const [],
      List<BridgePage> pages = const [],
      List<BridgeView> views = const [],
      List<BridgeAgentRole> agentRoles = const [],
      List<BridgeAgentGrant> agentGrants = const [],
      List<BridgeProposal> proposals = const [],
      int count = 0,
      bool arranged = false,
      String? text,
      List<BridgeParagraph> section = const [],
      String? language,
      BridgeMedia? media,
      BridgeDrawing? drawing,
      BridgeDatabase? database,
      List<BridgeRow> rows = const [],
      List<BridgeGroup> groups = const [],
      List<BridgeHit> hits = const [],
      List<BridgeTable> tables = const [],
      List<BridgeShown> shown = const [],
      String? icon,
      List<BridgeLine> lines = const [],
      List<BridgeComputed> totals = const [],
      BridgeChart? chart,
      BridgeConversation? conversation,
      List<BridgeResource> follows = const [],
      List<BridgeWorkspaceAutomation> automations = const [],
      List<BridgeRole> roles = const [],
      List<BridgeRoleAllows> allows = const [],
      List<BridgeComputed> formulas = const [],
      List<BridgeDependent> dependents = const [],
      List<BridgeAppEntry> apps = const [],
      BridgeApp? app,
      BridgeRowPage? rowPage,
      BridgeJoinedTables? joined,
      BridgeConversion? conversion,
      bool incomplete = false,
      BridgeIdOffer? idOffer,
    }) => BridgeAnswer(
      idOffer: idOffer,
      rowPage: rowPage,
      joined: joined,
      conversion: conversion,
      incomplete: incomplete,
      apps: apps,
      app: app,
      proposals: proposals,
      agentRoles: agentRoles,
      agentGrants: agentGrants,
      dependents: dependents,
      formulas: formulas,
      areas: areas,
      pages: pages,
      views: views,
      count: count,
      arranged: arranged,
      text: text,
      section: section,
      language: language,
      media: media,
      drawing: drawing,
      database: database,
      rows: rows,
      groups: groups,
      hits: hits,
      tables: tables,
      shown: shown,
      icon: icon,
      lines: lines,
      totals: totals,
      chart: chart,
      conversation: conversation,
      follows: follows,
      automations: automations,
      roles: roles,
      allows: allows,
    );
    final code = _isCode(query.block);
    return switch (query.kind) {
      .areas => answer(areas: window(areas), count: areas.length),
      .formulas => answer(formulas: formulaLast[query.block] ?? const []),
      .pages => answer(
        pages: query.page == null
            ? window(pages[query.area]!)
            : [
                for (final known in pages[query.area]!)
                  if (known.id == query.page) known,
              ],
        count: query.page == null ? pages[query.area]!.length : 1,
      ),
      .views => answer(
        views: [
          for (final view in window(views[query.page] ?? const <BridgeView>[]))
            _decoded(view),
        ],
        count: views[query.page]?.length ?? 0,
        arranged: (views[query.page] ?? const <BridgeView>[]).any(
          (view) => view.tile != null,
        ),
      ),
      .section => answer(
        section: _kindOf(query.page!, query.block!) == .section
            ? _section(query.block!)
            : const [],
      ),
      .tableDependents => answer(
        count: [
          for (final row in rows[query.block] ?? const <BridgeRow>[])
            if (rowWritten(row.id)) row,
        ].length,
        dependents: dependents[query.row ?? query.block] ?? const [],
      ),
      .blockMarkdown => answer(text: texts[query.block] ?? ''),
      .code => answer(
        text: code ? texts[query.block] : null,
        language: code ? languages[query.block] ?? '' : null,
      ),
      .math => answer(
        text: _kindOf(query.page!, query.block!) == .math
            ? texts[query.block]
            : null,
      ),
      .media => answer(media: media[query.block]),
      .drawing => answer(
        drawing: switch (whiteboards[query.block]) {
          final board? => BridgeDrawing(
            style: board.style,
            elements: _withinBudget([
              for (final element in board.elements)
                if (element.docPage >= query.start &&
                    element.docPage < query.start + query.limit)
                  element,
            ]),
          ),
          null when media.containsKey(query.block) => const BridgeDrawing(
            style: .handDrawn,
            elements: [],
          ),
          null => null,
        },
      ),
      .database => answer(database: databases[query.block]),
      .conversation => answer(conversation: conversations[query.block]),
      .chart => answer(
        chart: switch (charts[query.block]) {
          final setup? => BridgeChart(
            setup: setup,
            source: chartSource(setup),
            columns: [
              if (setup.source case final source?)
                ...?sourceFiles[(source, '')]?.columns,
            ],
            points: chartSource(setup) == null
                ? const []
                : chartPoints[query.block] ?? const [],
            usedBy: chartReaders[query.block] ?? const [],
          ),
          null => null,
        },
      ),
      .calculation => answer(
        lines: [
          for (final kept in calculations[query.block] ?? const <BridgeLine>[])
            line(
              kept.id,
              BridgeLineSetup(
                label: kept.label,
                formula: kept.formula,
                style: kept.style,
              ),
            ),
        ],
        follows: {
          for (final kept in calculations[query.block] ?? const <BridgeLine>[])
            for (final token in RegExp(
              r'\{([^}.]+)\.[^}.]+\}',
            ).allMatches(kept.formula))
              BridgeResource(kind: .table, block: token[1]),
        }.toList(),
      ),
      .rowPage => () {
        final place = _rowPlace(query);
        return answer(
          rowPage: place,
          text: place == null || !place.written
              ? null
              : textsOf(place.page).firstOrNull ?? '',
        );
      }(),
      .joinedTables => answer(
        joined: _resolved(
          views[query.page]!.firstWhere((view) => view.id == query.view),
          query.tables,
        ),
      ),
      .surplus => answer(
        rows: window(_crowded(query)),
        conversion: BridgeConversion(
          values: rows[query.block]!
              .where((row) => heldValues(_heldAt(row, query.field)).isNotEmpty)
              .length,
          fitting:
              rows[query.block]!
                  .where(
                    (row) => heldValues(_heldAt(row, query.field)).isNotEmpty,
                  )
                  .length -
              _crowded(query).length,
          kept: const [],
        ),
      ),
      .conversion => answer(conversion: _conversion(query)),
      .rows when query.view != null => _overTables(query, (inside, told) {
        final shown = _shownRows(inside);
        return answer(
          count: shown.length,
          rows: [for (final row in window(shown)) _nativeRow(row.id)],
          totals: [for (final total in query.totals) _total(shown, total)],
          incomplete: told.incomplete,
        );
      }),
      .groups when query.view != null => _overTables(
        query,
        (inside, told) =>
            answer(groups: _joinedGroups(inside), incomplete: told.incomplete),
      ),
      .rows => () {
        final shown = _shownRows(query);
        return answer(
          count: shown.length,
          rows: [for (final row in window(shown)) _withPage(row)],
          totals: [for (final total in query.totals) _total(shown, total)],
          follows: window(shown).isEmpty && query.totals.isEmpty
              ? const []
              : formulaTables[query.block] ?? const [],
        );
      }(),
      .groups => answer(
        groups: _groups(query),
        follows: formulaTables[query.block] ?? const [],
      ),
      .search => answer(hits: _search(query)),
      .idAtEnd => () {
        final id = _idAtEnd.firstMatch(query.search!)?[0];
        return answer(text: id, hits: id == null ? const [] : _rowsWithId(id));
      }(),
      .idOffer => answer(idOffer: idOffer(query.block!, query.search)),
      .workspace => answer(text: name, icon: icon),
      .tables => answer(count: tables.length, tables: window(tables)),
      .roles => answer(count: roles.length, roles: [...roles]),
      .apps => answer(apps: [...apps]),
      .proposals => answer(proposals: [...proposals]),
      .agentRoles => answer(agentRoles: [...agentRoles]),
      .agentGrants => answer(agentGrants: [...agentGrants]),
      .app => answer(app: appSummaries[query.block]),
      .allows => answer(
        allows: [
          for (final role in roles)
            BridgeRoleAllows(
              role: role.id,
              allows:
                  allowances[query.block]?[role.id] ??
                  role.setup.grants
                      .where(
                        (grant) =>
                            grant.kind == .workspace || grant.id == query.block,
                      )
                      .map((grant) => grant.allows)
                      .firstOrNull ??
                  nothing,
            ),
        ],
      ),
      .automations => answer(
        count: automations.length,
        automations: window(automations),
      ),
      .tableViews => () {
        if (!tables.any((table) => table.id == query.block)) {
          throw 'not found';
        }
        final shown = shownIn(query.block!);
        return answer(count: shown.length, shown: window(shown));
      }(),
    };
  }

  BridgeView _decoded(BridgeView view) => _withView(
    view,
    tabs: [
      for (final tab in view.tabs)
        changedTab(
          tab,
          sorts: [for (final sort in tab.sorts) _copiedSort(sort)],
          filters: [for (final filter in tab.filters) _copiedFilter(filter)],
        ),
    ],
  );

  BridgeSort _copiedSort(BridgeSort sort) =>
      BridgeSort(field: sort.field, descending: sort.descending);

  BridgeFilter _copiedFilter(BridgeFilter filter) => BridgeFilter(
    field: filter.field,
    matches: filter.matches,
    value: switch (filter.value) {
      final value? => BridgeCell(
        links: const [],
        kind: value.kind,
        text: value.text,
        number: value.number,
        checked: value.checked,
        files: [...value.files],
        options: [...value.options],
      ),
      null => null,
    },
    until: filter.until,
  );

  static final _asId = RegExp(r'^([a-z][a-z0-9]*)[ -]?(\d+)$');

  static final _idAtEnd = RegExp(r'\b[A-Za-z]+[ -]?\d+$');

  int? _numberOf(String text) =>
      int.tryParse(_asId.firstMatch(text.trim().toLowerCase())?[2] ?? '');

  String? _shownId(BridgeRow row) =>
      row.cells.where((cell) => cell.value.kind == .id).firstOrNull?.value.text;

  BridgeFilter _numbered(String table, BridgeFilter filter) {
    final ofId = databases[table]!.fields.any(
      (field) => field.id == filter.field && field.kind == .id,
    );
    final typed = filter.value?.text;
    if (!ofId || filter.matches == .contains || typed == null) {
      return filter;
    }
    final number = _numberOf(typed);
    if (number == null) throw '“$typed” is no ID of this Table.';
    return BridgeFilter(
      field: filter.field,
      matches: filter.matches,
      value: numberValue(number.toDouble()),
    );
  }

  String _freePrefix(BridgeMutation mutation) {
    final prefix = mutation.prefix!;
    for (final MapEntry(key: table, value: database) in databases.entries) {
      if (table != mutation.block &&
          database.fields.any((field) => field.prefix == prefix)) {
        throw '“$prefix” is already used in this Workspace.';
      }
    }
    return prefix;
  }

  List<BridgeHit> _rowsWithId(String text) {
    final asked = _asId.firstMatch(text.trim().toLowerCase());
    if (asked == null) return const [];
    final id = '${asked[1]}-${asked[2]}'.toUpperCase();
    return [
      for (final MapEntry(key: table, value: shown) in rows.entries)
        for (final row in shown)
          if (_shownId(row) == id) _rowHit(table, row),
    ];
  }

  BridgeHit _rowHit(String table, BridgeRow row) => BridgeHit(
    found: .row,
    id: '$table/${row.id}',
    rowPage: _rowPlaceOf(rowPageOf(row.id)),
    text: _rowText(table, row),
    shownId: _shownId(row),
  );

  List<BridgeHit> _search(BridgeQuery query) {
    final words = (query.search ?? '')
        .toLowerCase()
        .split(RegExp(r'[^\p{L}\p{N}]+', unicode: true))
        .where((word) => word.isNotEmpty)
        .toList();
    if (words.isEmpty) return const [];
    bool found(String text) {
      final held = text.toLowerCase().split(
        RegExp(r'[^\p{L}\p{N}]+', unicode: true),
      );
      return words.every((word) => held.any((one) => one.startsWith(word)));
    }

    return [
      for (final tree in pages.values)
        for (final page in tree)
          if (found(page.title))
            BridgeHit(
              found: .page,
              id: page.id,
              page: page.id,
              text: page.title,
            ),
      for (final table in tables)
        if (found(table.name))
          BridgeHit(found: .table, id: table.id, text: table.name),
      for (final listed in sourceList.values)
        for (final source in listed)
          if (found(source.name))
            BridgeHit(found: .source, id: source.id, text: source.name),
      for (final MapEntry(key: page, value: shown) in views.entries)
        for (final view in shown)
          if (view.kind == .section &&
              found(paragraphsOf(view.block).join('\n')))
            BridgeHit(
              found: .text,
              id: view.block,
              page: page,
              rowPage: _rowPlaceOf(page),
              text: paragraphsOf(view.block).join('\n'),
            ),
      for (final MapEntry(key: table, value: shown) in rows.entries)
        for (final row in shown)
          if (found(_rowText(table, row))) _rowHit(table, row),
      ..._rowsWithId(query.search!),
      for (final MapEntry(key: page, value: shown) in views.entries)
        for (final view in shown)
          if (media[view.block] case final file?)
            if (view.kind == .media && found(file.name))
              BridgeHit(
                found: .media,
                id: view.block,
                page: page,
                text: file.name,
              ),
    ];
  }

  String _rowText(String table, BridgeRow row) {
    final options = {
      for (final field in databases[table]?.fields ?? const <BridgeField>[])
        for (final option in field.options) option.id: option.name,
    };
    return [
      for (final cell in row.cells)
        switch (cell.value.kind) {
          .text || .date => cell.value.text ?? '',
          .select || .options => [
            for (final id in heldValues(cell.value)) options[id] ?? '',
          ].join(' '),
          _ => '',
        },
    ].where((text) => text.isNotEmpty).join(', ');
  }

  BridgeRowPage? _rowPlace(BridgeQuery query) =>
      _rowPlaceOf(query.page ?? rowPageOf(query.row!));

  BridgeRowPage? _rowPlaceOf(String page) {
    for (final table in tables) {
      for (final row in rows[table.id] ?? const <BridgeRow>[]) {
        if (rowPageOf(row.id) != page) continue;
        views.putIfAbsent(page, () => []);
        return BridgeRowPage(
          page: page,
          area: table.area,
          table: table.id,
          row: row.id,
          title: _titleOfRow(table.id, row.id),
          written: rowWritten(row.id),
        );
      }
    }
    return null;
  }

  String _titleOfRow(String table, String id) {
    final first = databases[table]?.fields
        .where((field) => field.kind != .id)
        .firstOrNull
        ?.id;
    return rows[table]!
            .firstWhere((row) => row.id == id)
            .cells
            .where((cell) => cell.field == first)
            .firstOrNull
            ?.value
            .text ??
        '';
  }

  BridgeRow _withPage(BridgeRow row) => BridgeRow(
    id: row.id,
    cells: [
      for (final cell in row.cells)
        cell.value.links.isEmpty
            ? cell
            : BridgeFieldCell(
                field: cell.field,
                value: BridgeCell(
                  kind: cell.value.kind,
                  number: 0,
                  checked: false,
                  files: const [],
                  links: [
                    for (final link in cell.value.links)
                      BridgeLinkedRow(
                        id: link.id,
                        name: link.name,
                        shownId: link.shownId,
                        page: rowWritten(link.id),
                      ),
                  ],
                ),
              ),
    ],
    computed: row.computed,
    page: rowWritten(row.id),
  );

  List<BridgeGroup> _groups(BridgeQuery query) {
    final field = databases[query.block]!.fields.firstWhere(
      (field) => field.id == query.field,
    );
    final shown = _shownRows(
      BridgeQuery(
        kind: .rows,
        page: query.page,
        block: query.block,
        start: 0,
        limit: 0,
        sorts: query.sorts,
        filters: query.filters,
        search: query.search,
        totals: const [],
      ),
    );
    BridgeCell? held(BridgeRow row) =>
        row.cells.where((cell) => cell.field == field.id).firstOrNull?.value;
    final values = switch (field.kind) {
      .checkbox => [checkboxCell(false), checkboxCell(true)],
      .text || .number => [
        emptyCell,
        ...distinctValues([for (final row in shown) ?held(row)]),
      ],
      _ => [
        emptyCell,
        for (final option in field.options) selectCell(option.id),
      ],
    };
    List<BridgeRow> within(BridgeCell value) => [
      for (final row in shown)
        if (switch (value.kind) {
          .checkbox => (held(row)?.checked ?? false) == value.checked,
          .empty => held(row) == null,
          .number => held(row)?.number == value.number,
          .select => heldValues(held(row)).contains(value.text),
          _ => held(row)?.text == value.text,
        })
          row,
    ];
    int placesOf(BridgeRow row) => heldValues(held(row)).length;
    bool first(BridgeRow row, BridgeCell value) =>
        placesOf(row) < 2 || heldValues(held(row)).first == value.text;
    return [
      for (final value in values)
        if (value.kind != .empty || within(value).isNotEmpty)
          BridgeGroup(
            value: value,
            count: within(value).length,
            again: within(value).where((row) => !first(row, value)).length,
            spread: within(value)
                .where((row) => first(row, value) && placesOf(row) > 1)
                .length,
            rows: [
              for (final row in within(value).take(query.limit)) _withPage(row),
            ],
            totals: [
              for (final total in query.totals) _total(within(value), total),
            ],
          ),
    ];
  }

  List<BridgeRow> _shownRows(BridgeQuery query) {
    BridgeCell? cellOf(BridgeRow row, String field) =>
        row.cells.where((cell) => cell.field == field).firstOrNull?.value;
    bool passes(BridgeRow row, BridgeFilter filter) {
      final cell = cellOf(row, filter.field);
      final value = filter.value;
      return switch (filter.matches) {
        .between =>
          cell?.text != null &&
              cell!.text!.compareTo(value!.text!) >= 0 &&
              cell.text!.compareTo(filter.until!) <= 0,
        .thisRow =>
          cell?.links.any((link) => rowPageOf(link.id) == query.page) ?? false,
        .empty => cell == null,
        .notEmpty => cell != null,
        .contains =>
          cell?.text?.toLowerCase().contains(value!.text!.toLowerCase()) ??
              false,
        .anyOf => heldValues(value).any(heldValues(cell).contains),
        .allOf => heldValues(value).every(heldValues(cell).contains),
        .noneOf => !heldValues(value).any(heldValues(cell).contains),
        .is_ when cell?.kind == .options => heldValues(
          cell,
        ).contains(value!.text),
        .is_ =>
          (cell != null &&
                  cell.kind == value!.kind &&
                  cell.text == value.text &&
                  cell.number == value.number &&
                  cell.checked == value.checked) ||
              (cell == null && value!.kind == .checkbox && !value.checked),
        .isNot => !passes(
          row,
          BridgeFilter(field: filter.field, matches: .is_, value: value),
        ),
        .above || .below => throw UnimplementedError(
          'Automation conditions filter no View',
        ),
      };
    }

    final search = query.search?.toLowerCase() ?? '';
    final options = {
      for (final field in databases[query.block]?.fields ?? <BridgeField>[])
        for (final option in field.options) option.id: option.name,
    };
    bool found(BridgeRow row) => row.cells.any(
      (cell) => switch (cell.value.kind) {
        .text || .id => cell.value.text!.toLowerCase().contains(search),
        .select || .options => heldValues(
          cell.value,
        ).any((id) => options[id]?.toLowerCase().contains(search) ?? false),
        _ => false,
      },
    );
    final shown = [
      for (final row in rows[query.block] ?? const <BridgeRow>[])
        if ((query.row == null || row.id == query.row) &&
            query.filters.every((filter) => passes(row, filter)) &&
            (query.within == null || passes(row, query.within!)) &&
            (search.isEmpty || found(row)))
          row,
    ];
    if (query.sorts.isNotEmpty) {
      Comparable<Object?>? key(BridgeRow row, String field) {
        final cell = cellOf(row, field);
        return cell == null
            ? null
            : (cell.kind == .number
                      ? cell.number
                      : cell.text ?? cell.options.firstOrNull ?? '')
                  as Comparable<Object?>;
      }

      final places = {for (final (at, row) in shown.indexed) row.id: at};
      shown.sort((a, b) {
        for (final sort in query.sorts) {
          final order = switch ((key(a, sort.field), key(b, sort.field))) {
            (null, null) => 0,
            (null, _) => 1,
            (_, null) => -1,
            (final a?, final b?) =>
              sort.descending ? b.compareTo(a) : a.compareTo(b),
          };
          if (order != 0) return order;
        }
        return places[a.id]!.compareTo(places[b.id]!);
      });
    }
    return shown;
  }
}

List<BridgeCell> distinctValues(List<BridgeCell> cells) {
  final kept = <BridgeCell>[];
  for (final cell in cells) {
    if (!kept.any(
      (known) =>
          known.kind == cell.kind &&
          known.text == cell.text &&
          known.number == cell.number,
    )) {
      kept.add(cell);
    }
  }
  kept.sort(
    (a, b) => a.kind == .number
        ? a.number.compareTo(b.number)
        : (a.text ?? '').toLowerCase().compareTo((b.text ?? '').toLowerCase()),
  );
  return kept;
}

const emptyCell = BridgeCell(
  links: [],
  kind: .empty,
  number: 0,
  checked: false,
  files: [],
);

BridgeCell checkboxCell(bool checked) => _cell(.checkbox, checked: checked);

BridgeCell selectCell(String option) => _cell(.select, text: option);

BridgeCell _cell(BridgeCellKind kind, {String? text, bool checked = false}) =>
    BridgeCell(
      links: const [],
      kind: kind,
      text: text,
      number: 0,
      checked: checked,
      files: const [],
    );
