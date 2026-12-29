import 'package:flutter/material.dart';

import '../agent/pull_request_checks.dart' show reviewDecisions;
import '../agent/pull_request_order.dart';
import '../controls.dart';
import '../hidden_characters.dart';
import '../menu.dart';
import '../rust/api/git.dart';
import '../rust/api/source.dart';
import '../rust/third_party/meta_harness_core.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'repository_columns.dart';
import 'repository_rows.dart';
import 'table_query.dart' show QueryChip;

const _untold = {'state': 'open', 'involvement': 'all'};

class const FilterSection({
  required final String field,
  required final String title,
  required final List<(String value, String label)> choices,
  final String? any,
  final bool several = false,
  final Map<String, String> blocked = const {},
}) {
  bool get _hides => field == 'hidden';

  String labelOf(String value) =>
      choices.where((choice) => choice.$1 == value).firstOrNull?.$2 ??
      escapeHidden(value);
}

const _trackers = {
  'github': 'GitHub',
  'gitlab': 'GitLab',
  'linear': 'Linear',
  'jira': 'Jira',
};

String trackerNameOf(String tracker) => _trackers[tracker] ?? tracker;

List<IssueTracker> _trackersOf(BridgeIssueListing? listing) {
  final trackers = <String, IssueTracker>{};
  for (final tracker in listing?.trackers ?? const <IssueTracker>[]) {
    final held = trackers[tracker.host];
    if (held == null || (!held.configured && tracker.configured)) {
      trackers[tracker.host] = tracker;
    }
  }
  return [...trackers.values];
}

List<FilterSection> filtersOf(
  BridgeSourceList kind,
  List<RepositoryRow> rows, {
  BridgeIssueListing? listing,
  BridgeIssueCandidates? candidates,
  Set<String> held = const {},
  bool projects = false,
}) {
  List<(String, String)> offered(
    List<BridgeIssueChoice>? read,
    List<String> Function(IssueSummary issue) of,
  ) {
    if (read != null) {
      return [for (final choice in read) (choice.value, choice.shown)];
    }
    final values = <String>{
      for (final row in rows)
        if (row case IssueRow(:final summary)) ...of(summary),
    };
    return [for (final value in values.toList()..sort()) (value, value)];
  }

  final trackers = projects ? _trackersOf(listing) : const <IssueTracker>[];
  return switch (kind) {
    .pullRequests => const [
      FilterSection(
        field: 'state',
        title: 'State',
        choices: [
          ('open', 'Open'),
          ('closed', 'Closed'),
          ('merged', 'Merged'),
          ('all', 'All'),
        ],
      ),
      FilterSection(
        field: 'involvement',
        title: 'Involvement',
        choices: [
          ('all', 'Everyone'),
          ('reviewing', 'Reviewing'),
          ('authored', 'Authored'),
        ],
      ),
      FilterSection(
        field: 'draft',
        title: 'Draft',
        choices: [('only', 'Drafts only'), ('hide', 'Hide drafts')],
      ),
      FilterSection(field: 'review', title: 'Review', choices: reviewDecisions),
      FilterSection(
        field: 'checks',
        title: 'Checks',
        choices: [('passing', 'Passing'), ('failing', 'Failing')],
      ),
    ],
    .issues => [
      FilterSection(
        field: 'state',
        title: 'State',
        choices: [('open', 'Open'), ('closed', 'Closed'), ('all', 'All')],
      ),
      FilterSection(
        field: 'involvement',
        title: 'Involvement',
        choices: [
          ('all', 'Everyone'),
          ('assigned', 'Assigned to me'),
          ('authored', 'Opened by me'),
          ('mentioned', 'Mentioning me'),
        ],
      ),
      FilterSection(
        field: 'labels',
        title: 'Labels',
        several: true,
        choices: offered(candidates?.labels, (issue) => issue.labels),
      ),
      FilterSection(
        field: 'assignee',
        title: 'Assignee',
        any: 'Anyone',
        choices: offered(candidates?.assignees, (issue) => issue.assignees),
      ),
      if (held.contains('hidden') ||
          projects && (listing?.projects.isNotEmpty ?? false))
        FilterSection(
          field: 'hidden',
          title: 'Projects',
          several: true,
          choices: [
            for (final project
                in listing?.projects ?? const <BridgeIssueProject>[])
              (project.id, project.title),
          ],
        ),
      if (trackers.isNotEmpty || held.contains('host'))
        FilterSection(
          field: 'host',
          title: 'Tracker',
          any: 'All',
          choices: [
            for (final IssueTracker(:tracker, :host) in trackers)
              (
                host,
                trackers.length > 1 && trackerNameOf(tracker) == host
                    ? escapeHidden(host)
                    : '${trackerNameOf(tracker)} (${escapeHidden(host)})',
              ),
          ],
          blocked: {
            for (final tracker in trackers)
              if (!tracker.configured)
                tracker.host: tracker.detail ?? 'Unavailable',
          },
        ),
    ],
    .branches => const [],
  };
}

class const BoundedStrip({
  super.key,
  required final double height,
  required final EdgeInsets padding,
  required final Widget child,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => ConstrainedBox(
    constraints: BoxConstraints(maxHeight: height),
    child: SingleChildScrollView(
      primary: false,
      padding: padding,
      child: child,
    ),
  );
}

const _chipTitles = {'labels': 'Label', 'hidden': 'Hidden'};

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
                '${_chipTitles[section.field] ?? section.title}: '
                '${section.labelOf(filter.value)}',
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
  final VoidCallback? onFilters,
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
    if (kind == .issues) ('created', 'Newest'),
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
    final several = section.several;
    final offered = [
      for (final value in values)
        if (section.choices.every((choice) => choice.$1 != value))
          (value, section.labelOf(value)),
      ...section.choices,
    ];
    return MenuRow.submenu(
      label: section.title,
      detail: section._hides
          ? (values.isEmpty ? 'All' : '${values.length} hidden')
          : shown.isEmpty
          ? section.any
          : shown.map(section.labelOf).join(', '),
      submenu: [
        if (section.any case final any?)
          MenuRow(
            label: any,
            checked: values.isEmpty,
            onTap: () => choose(() => onFilter(field, null)),
          ),
        if (section._hides && values.isNotEmpty)
          MenuRow(label: 'Show all', onTap: () => onFilter(field, null)),
        for (final (value, label) in offered)
          MenuRow(
            label: label,
            leading: several
                ? SmallIcon(
                    shown.contains(value) != section._hides
                        ? LucideIcons.squareCheck
                        : LucideIcons.square,
                    null,
                  )
                : null,
            checked: !several && shown.contains(value),
            disabledReason: section.blocked[value],
            onTap: section.blocked.containsKey(value)
                ? null
                : several
                ? () => onFilter(field, value)
                : () => choose(() => onFilter(field, value)),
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
                  onOpen: onFilters,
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
          BoundedStrip(
            height: 64,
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
