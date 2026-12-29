import 'package:flutter/material.dart';

import '../agent/pull_request_checks.dart' show reviewDecisions;
import '../agent/pull_request_order.dart';
import '../controls.dart';
import '../menu.dart';
import '../rust/api/source.dart';
import '../rust/third_party/meta_harness_core.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'repository_columns.dart';
import 'repository_rows.dart';
import 'table_query.dart' show QueryChip;

const _untold = {'state': 'open', 'involvement': 'all'};

typedef FilterSection = ({
  String field,
  String title,
  List<(String value, String label)> choices,
});

List<FilterSection> filtersOf(BridgeSourceList kind, List<RepositoryRow> rows) {
  List<String> loaded(List<String> Function(IssueSummary issue) of) {
    final values = <String>{
      for (final row in rows)
        if (row case IssueRow(:final summary)) ...of(summary),
    };
    return values.toList()..sort();
  }

  return switch (kind) {
    .pullRequests => const [
      (
        field: 'state',
        title: 'State',
        choices: [
          ('open', 'Open'),
          ('closed', 'Closed'),
          ('merged', 'Merged'),
          ('all', 'All'),
        ],
      ),
      (
        field: 'involvement',
        title: 'Involvement',
        choices: [
          ('all', 'Everyone'),
          ('reviewing', 'Reviewing'),
          ('authored', 'Authored'),
        ],
      ),
      (
        field: 'draft',
        title: 'Draft',
        choices: [('only', 'Drafts only'), ('hide', 'Hide drafts')],
      ),
      (field: 'review', title: 'Review', choices: reviewDecisions),
      (
        field: 'checks',
        title: 'Checks',
        choices: [('passing', 'Passing'), ('failing', 'Failing')],
      ),
    ],
    .issues => [
      (
        field: 'state',
        title: 'State',
        choices: [('open', 'Open'), ('closed', 'Closed'), ('all', 'All')],
      ),
      (
        field: 'involvement',
        title: 'Involvement',
        choices: [
          ('all', 'Everyone'),
          ('assigned', 'Assigned to me'),
          ('authored', 'Opened by me'),
          ('mentioned', 'Mentioning me'),
        ],
      ),
      (
        field: 'labels',
        title: 'Labels',
        choices: [
          for (final label in loaded((issue) => issue.labels)) (label, label),
        ],
      ),
      (
        field: 'assignee',
        title: 'Assignee',
        choices: [
          for (final name in loaded((issue) => issue.assignees)) (name, name),
        ],
      ),
    ],
    .branches => const [],
  };
}

String _labelIn(FilterSection section, String value) =>
    section.choices.where((choice) => choice.$1 == value).firstOrNull?.$2 ??
    value;

typedef FilterChip = ({String field, String value, String label});

List<FilterChip> chipsOf(
  List<FilterSection> filters,
  List<BridgeSourceFilter> held,
) => [
  for (final section in filters)
    if (!_untold.containsKey(section.field))
      for (final filter in held)
        if (filter.field == section.field)
          (
            field: filter.field,
            value: filter.value,
            label:
                '${section.field == 'labels' ? 'Label' : section.title}: '
                '${_labelIn(section, filter.value)}',
          ),
];

class const RepositoryToolbar({
  super.key,
  required final BridgeSourceList kind,
  required final String nouns,
  required final RepositoryList? list,
  required final List<FilterSection> filters,
  required final List<BridgeSourceFilter> held,
  required final List<RepositoryColumn> columns,
  required final String? sort,
  required final Set<String> hidden,
  required final List<String> groups,
  required final String? group,
  required final bool compact,
  required final TextEditingController search,
  required final FocusNode searchFocus,
  required final Listenable changes,
  required final ValueChanged<String> onSearch,
  required final void Function(String field, String? value) onFilter,
  required final VoidCallback onClear,
  required final ValueChanged<String?> onSort,
  required final ValueChanged<String> onGroup,
  required final ValueChanged<String> onToggleColumn,
  required final VoidCallback onRefresh,
}) extends StatelessWidget {
  static const _groupLabels = {
    'none': 'None',
    'involvement': 'Involvement',
    'project': 'Project',
  };

  List<(String?, String)> get _sorts => [
    if (kind == .pullRequests)
      for (final by in PullRequestSort.values)
        (by == PullRequestSort.updated ? null : by.name, by.label)
    else
      (null, kind == .branches ? 'Default order' : 'Recently updated'),
    for (final column in columns)
      if (column.sortable)
        (column.id, column.id == 'number' ? 'Number' : '${column.label} A–Z'),
  ];

  List<String> _valuesOf(String field) => [
    for (final filter in held)
      if (filter.field == field) filter.value,
  ];

  MenuRow _filterRow(FilterSection section, ValueChanged<VoidCallback> choose) {
    final field = section.field;
    final values = _valuesOf(field);
    final shown = values.isEmpty ? [?_untold[field]] : values;
    return MenuRow.submenu(
      label: section.title,
      detail: shown.isEmpty
          ? null
          : [for (final value in shown) _labelIn(section, value)].join(', '),
      submenu: [
        for (final (value, label) in section.choices)
          MenuRow(
            label: label,
            checked: shown.contains(value),
            onTap: () => choose(() => onFilter(field, value)),
          ),
      ],
    );
  }

  Widget _button(
    String label,
    IconData icon,
    VoidCallback? open, {
    String? tooltip,
  }) => compact
      ? LiquidIconButton(
          icon: icon,
          tooltip: tooltip ?? label,
          onPressed: open,
          disabledReason: 'Loading…',
        )
      : SecondaryButton(label: label, icon: icon, onPressed: open);

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final list = this.list;
    final chips = chipsOf(filters, held);
    final sorts = _sorts;
    final sorted =
        sorts.where((by) => by.$1 == sort).firstOrNull?.$2 ?? sorts.first.$2;
    return Column(
      crossAxisAlignment: .stretch,
      children: [
        Padding(
          padding: .symmetric(
            horizontal: compact ? WsMetrics.space4 : WsMetrics.space7,
            vertical: WsMetrics.space2,
          ),
          child: Row(
            spacing: WsMetrics.space2,
            children: [
              SmallIcon(LucideIcons.search, ws.textMuted),
              Expanded(
                child: CallbackShortcuts(
                  bindings: {
                    const SingleActivator(.escape): () {
                      search.clear();
                      onSearch('');
                    },
                  },
                  child: TextField(
                    key: const Key('repository search'),
                    controller: search,
                    focusNode: searchFocus,
                    onChanged: onSearch,
                    style: TextStyle(
                      fontSize: WsMetrics.fsProse,
                      color: ws.text,
                    ),
                    decoration: .collapsed(
                      hintText: 'Search $nouns',
                      hintStyle: TextStyle(color: ws.textFaint),
                    ),
                  ),
                ),
              ),
              if (filters.isNotEmpty)
                MenuButton<VoidCallback>(
                  key: const Key('filter'),
                  width: 280,
                  end: true,
                  listenable: changes,
                  trigger: (open) =>
                      _button('Filter', LucideIcons.listFilter, open),
                  onSelected: (run) => run(),
                  entries: (choose) => [
                    for (final section in filters) _filterRow(section, choose),
                    if (chips.isNotEmpty) ...[
                      const MenuDivider(),
                      MenuRow(
                        label: 'Clear filters',
                        onTap: () => choose(onClear),
                      ),
                    ],
                  ],
                ),
              MenuButton<VoidCallback>(
                key: const Key('sort'),
                width: 220,
                end: true,
                trigger: (open) => _button(
                  sorted,
                  LucideIcons.arrowUp,
                  open,
                  tooltip: 'Sort: $sorted',
                ),
                onSelected: (run) => run(),
                entries: (choose) => [
                  const MenuHeading('Sorts the loaded rows'),
                  for (final (by, label) in sorts)
                    MenuRow(
                      label: label,
                      checked: by == sort,
                      onTap: () => choose(() => onSort(by)),
                    ),
                  if (groups.isNotEmpty) ...[
                    const MenuDivider(),
                    const MenuHeading('Group'),
                    for (final by in groups)
                      MenuRow(
                        label: _groupLabels[by]!,
                        checked: by == group,
                        onTap: () => choose(() => onGroup(by)),
                      ),
                  ],
                ],
              ),
              if (!compact)
                MenuButton<VoidCallback>(
                  key: const Key('columns'),
                  width: 220,
                  end: true,
                  trigger: (open) =>
                      _button('Columns', LucideIcons.slidersHorizontal, open),
                  onSelected: (run) => run(),
                  entries: (choose) => [
                    const MenuHeading('Columns'),
                    for (final column in columns)
                      if (column.id != 'title')
                        MenuRow(
                          label: column.label,
                          checked: !hidden.contains(column.id),
                          onTap: () => choose(() => onToggleColumn(column.id)),
                        ),
                  ],
                ),
              LiquidIconButton(
                key: const Key('refresh'),
                icon: LucideIcons.refreshCw,
                tooltip: 'Refresh $nouns',
                spinning: list?.loading ?? false,
                onPressed: list == null || list.rateLimited ? null : onRefresh,
                disabledReason: list == null ? 'Loading…' : 'The rate limit is reached. Refresh is available again in a minute.',
              ),
            ],
          ),
        ),
        if (chips.isNotEmpty)
          Padding(
            padding: .fromLTRB(
              compact ? WsMetrics.space4 : WsMetrics.space7,
              0,
              WsMetrics.space4,
              WsMetrics.space2,
            ),
            child: Wrap(
              spacing: WsMetrics.space2,
              runSpacing: WsMetrics.space1,
              children: [
                for (final (:field, :value, :label) in chips)
                  QueryChip(label: label, onTap: () => onFilter(field, value)),
              ],
            ),
          ),
      ],
    );
  }
}
