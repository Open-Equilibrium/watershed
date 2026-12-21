import 'package:flutter/material.dart';

import '../agent/pull_request_checks.dart' show reviewDecisions;
import '../controls.dart';
import '../rust/api/git.dart';
import '../rust/api/source.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'repository_columns.dart';
import 'repository_rows.dart';
import 'table_query.dart';

const _scopeFields = {'state', 'involvement'};

typedef FilterSection = ({
  String field,
  String title,
  List<(String value, String label)> choices,
});

List<FilterSection> filtersOf(BridgeSourceList kind, List<RepositoryRow> rows) {
  List<String> loaded(List<String> Function(BridgeIssueSummary issue) of) {
    final values = <String>{
      for (final row in rows)
        if (row case IssueRow(:final summary)) ...of(summary),
    };
    return values.toList()..sort();
  }

  return switch (kind) {
    BridgeSourceList.pullRequests => const [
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
    BridgeSourceList.issues => [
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
    BridgeSourceList.branches => const [],
  };
}

Map<String, String> chipsOf(
  List<FilterSection> filters,
  Map<String, String> values,
) => {
  for (final section in filters)
    if (!_scopeFields.contains(section.field) && values[section.field] != null)
      section.field: values[section.field]!,
};

class RepositoryToolbar extends StatelessWidget {
  const RepositoryToolbar({
    super.key,
    required this.kind,
    required this.nouns,
    required this.list,
    required this.filters,
    required this.values,
    required this.columns,
    required this.sort,
    required this.hidden,
    required this.onSearch,
    required this.onFilter,
    required this.onSort,
    required this.onToggleColumn,
    required this.onRefresh,
  });

  final BridgeSourceList kind;
  final String nouns;
  final RepositoryList? list;
  final List<FilterSection> filters;
  final Map<String, String> values;
  final List<RepositoryColumn> columns;
  final String? sort;
  final Set<String> hidden;
  final ValueChanged<String> onSearch;
  final void Function(String field, String? value) onFilter;
  final ValueChanged<String?> onSort;
  final ValueChanged<String> onToggleColumn;
  final VoidCallback onRefresh;

  String _labelOf(String field, String value) =>
      filters
          .where((section) => section.field == field)
          .firstOrNull
          ?.choices
          .where((choice) => choice.$1 == value)
          .firstOrNull
          ?.$2 ??
      value;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final list = this.list;
    final chips = chipsOf(filters, values);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Padding(
          padding: const EdgeInsets.all(WsMetrics.space4),
          child: Wrap(
            spacing: WsMetrics.space2,
            runSpacing: WsMetrics.space2,
            crossAxisAlignment: WrapCrossAlignment.center,
            children: [
              SizedBox(
                width: 220,
                child: TextField(
                  key: const Key('repository search'),
                  onChanged: onSearch,
                  style: TextStyle(fontSize: WsMetrics.fsProse, color: ws.text),
                  decoration: InputDecoration.collapsed(
                    hintText: 'Search $nouns…',
                    hintStyle: TextStyle(color: ws.textFaint),
                  ),
                ),
              ),
              if (filters.isNotEmpty)
                QueryAnchor(
                  anchor: (toggle, open) => SecondaryButton(
                    label: 'Filter',
                    icon: LucideIcons.listFilter,
                    onPressed: toggle,
                  ),
                  menu: (close) => ChoiceMenu(
                    onClose: close,
                    sections: [
                      for (final section in filters)
                        (
                          label: section.title,
                          choices: [
                            for (final (value, label) in section.choices)
                              (
                                icon: LucideIcons.circleDot,
                                label: label,
                                checked: values[section.field] == value,
                                onTap: () => onFilter(
                                  section.field,
                                  values[section.field] == value &&
                                          !_scopeFields.contains(section.field)
                                      ? null
                                      : value,
                                ),
                              ),
                          ],
                        ),
                    ],
                  ),
                ),
              QueryAnchor(
                anchor: (toggle, open) => SecondaryButton(
                  key: const Key('sort'),
                  label: 'Sort',
                  icon: LucideIcons.arrowUp,
                  onPressed: toggle,
                ),
                menu: (close) => ChoiceMenu(
                  onClose: close,
                  sections: [
                    (
                      label: 'Sorts the loaded rows',
                      choices: [
                        (
                          icon: LucideIcons.clock,
                          label: kind == BridgeSourceList.branches
                              ? 'Default order'
                              : 'Recently updated',
                          checked: sort == null,
                          onTap: () => onSort(null),
                        ),
                        for (final column in columns)
                          if (column.sortable)
                            (
                              icon: LucideIcons.arrowUp,
                              label: column.id == 'number'
                                  ? 'Number'
                                  : '${column.label} A–Z',
                              checked: sort == column.id,
                              onTap: () => onSort(column.id),
                            ),
                      ],
                    ),
                  ],
                ),
              ),
              QueryAnchor(
                anchor: (toggle, open) => SecondaryButton(
                  label: 'Columns',
                  icon: LucideIcons.slidersHorizontal,
                  onPressed: toggle,
                ),
                menu: (close) => ChoiceMenu(
                  onClose: close,
                  sections: [
                    (
                      label: 'Columns',
                      choices: [
                        for (final column in columns)
                          if (column.id != 'title')
                            (
                              icon: LucideIcons.list,
                              label: column.label,
                              checked: !hidden.contains(column.id),
                              onTap: () => onToggleColumn(column.id),
                            ),
                      ],
                    ),
                  ],
                ),
              ),
              LiquidIconButton(
                key: const Key('refresh'),
                icon: LucideIcons.refreshCw,
                tooltip: 'Refresh',
                spinning: list?.loading ?? false,
                onPressed: list == null || list.rateLimited ? null : onRefresh,
                disabledReason: list == null ? 'Loading…' : 'GitHub’s rate limit is reached. Refresh is available again in a minute.',
              ),
            ],
          ),
        ),
        if (chips.isNotEmpty)
          Padding(
            padding: const EdgeInsets.fromLTRB(
              WsMetrics.space4,
              0,
              WsMetrics.space4,
              WsMetrics.space2,
            ),
            child: Wrap(
              spacing: WsMetrics.space2,
              children: [
                for (final chip in chips.entries)
                  QueryChip(
                    label: _labelOf(chip.key, chip.value),
                    onTap: () => onFilter(chip.key, null),
                  ),
              ],
            ),
          ),
      ],
    );
  }
}
