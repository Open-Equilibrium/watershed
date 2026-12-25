import 'dart:convert';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../rust/api/git.dart';
import '../rust/api/source.dart';
import '../theme/theme.dart';

@immutable
class const IssueFilters({
  final String state = 'open',
  final String involvement = 'all',
  final List<String> labels = const [],
  final String? assignee,
  final String sort = 'updated',
  final List<String> hidden = const [],
  final String query = '',
  final Map<String, String> shown = const {},
  final String? host,
}) {
  factory IssueFilters.fromJson(Map<String, Object?> json) {
    String pick(String key, Set<String> allowed, String fallback) =>
        switch (json[key]) {
          final String value when allowed.contains(value) => value,
          _ => fallback,
        };
    List<String> strings(String key) => switch (json[key]) {
      final List<Object?> list => [...list.whereType<String>()],
      _ => const [],
    };
    return IssueFilters(
      state: pick('state', const {'open', 'closed', 'all'}, 'open'),
      involvement: pick('involvement', const {
        'all',
        'assigned',
        'authored',
        'mentioned',
      }, 'all'),
      labels: strings('labels'),
      assignee: switch (json['assignee']) {
        final String value => value,
        _ => null,
      },
      sort: pick('sort', const {'updated', 'created'}, 'updated'),
      hidden: strings('hidden'),
      query: switch (json['query']) {
        final String value => value,
        _ => '',
      },
      shown: switch (json['shown']) {
        final Map<Object?, Object?> map => {
          for (final MapEntry(:key, :value) in map.entries)
            if ((key, value) case (final String k, final String v)) k: v,
        },
        _ => const {},
      },
      host: switch (json['host']) {
        final String value when value.isNotEmpty => value,
        _ => null,
      },
    );
  }

  String shownLabel(String value) => shown[value] ?? escapeHidden(value);

  int get count =>
      (state == 'open' ? 0 : 1) +
      (involvement == 'all' ? 0 : 1) +
      labels.length +
      (assignee == null ? 0 : 1);

  IssueFilters copyWith({
    String? state,
    String? involvement,
    List<String>? labels,
    String? Function()? assignee,
    String? sort,
    List<String>? hidden,
    String? query,
    Map<String, String>? shown,
    String? Function()? host,
  }) => IssueFilters(
    state: state ?? this.state,
    involvement: involvement ?? this.involvement,
    labels: labels ?? this.labels,
    assignee: assignee == null ? this.assignee : assignee(),
    sort: sort ?? this.sort,
    hidden: hidden ?? this.hidden,
    query: query ?? this.query,
    shown: {...this.shown, ...?shown},
    host: host == null ? this.host : host(),
  );

  BridgeIssueQuery bridgeQuery({
    Map<String, String> cursors = const {},
    String? project,
  }) => BridgeIssueQuery(
    project: project,
    state: state,
    involvement: involvement,
    query: query.isEmpty ? null : query,
    labels: labels,
    assignee: assignee,
    sort: sort == 'updated' ? null : sort,
    hiddenProjects: hidden,
    host: host,
    cursors: [
      for (final MapEntry(:key, :value) in cursors.entries)
        BridgeIssueCursor(key: key, cursor: value),
    ],
  );

  Map<String, Object?> toJson() => {
    'state': state,
    'involvement': involvement,
    'labels': labels,
    'assignee': ?assignee,
    'sort': sort,
    'hidden': hidden,
    'query': query,
    'shown': {for (final label in labels) label: ?shown[label]},
    'host': ?host,
  };

  @override
  bool operator ==(Object other) =>
      other is IssueFilters &&
      jsonEncode(other.toJson()) == jsonEncode(toJson());

  @override
  int get hashCode => jsonEncode(toJson()).hashCode;
}

typedef IssueView = ({String name, IssueFilters filters});

BridgeSourceTabSetup sourceTabSetupOf(IssueFilters filters) =>
    BridgeSourceTabSetup(
      filters: [
        BridgeSourceFilter(field: 'state', value: filters.state),
        if (filters.involvement != 'all')
          BridgeSourceFilter(field: 'involvement', value: filters.involvement),
        if (filters.assignee case final assignee?)
          BridgeSourceFilter(field: 'assignee', value: assignee),
        if (filters.labels.firstOrNull case final label?)
          BridgeSourceFilter(field: 'labels', value: label),
      ],
      hidden: const [],
      order: const [],
    );

List<String> leftOutOfTab(IssueFilters filters) => [
  for (final label in filters.labels.skip(1))
    'the label “${filters.shownLabel(label)}”',
  if (filters.query.isNotEmpty) 'the search “${filters.query}”',
  if (filters.sort == 'created') 'the order by newest',
];

IssueFilters _filtersOf(Object? json) => .fromJson(switch (json) {
  final Map<Object?, Object?> map => {
    for (final MapEntry(:key, :value) in map.entries)
      if (key case final String name) name: value,
  },
  _ => const {},
});

class IssueViews() extends ValueNotifier<List<IssueView>> {
  this : super(const []);

  Future<void> Function(Map<String, Object?> json)? saveTo;

  var remembered = const IssueFilters();

  void restore(Map<String, Object?>? json) {
    final views = json?['views'];
    value =
        [
          if (views is List)
            for (final view in views.whereType<Map<Object?, Object?>>())
              if (view['name'] case final String name)
                (name: name, filters: _filtersOf(view['filters'])),
        ].fold<List<IssueView>>([], (kept, view) {
          if (view.name.trim().isNotEmpty &&
              kept.every((held) => held.name != view.name)) {
            kept.add(view);
          }
          return kept;
        });
    remembered = _filtersOf(json?['filters']);
  }

  Future<void> change(List<IssueView> views) async {
    value = views;
    await _save();
  }

  Future<void> remember(IssueFilters filters) async {
    if (filters == remembered) return;
    remembered = filters;
    await _save();
  }

  Future<void> _save() async => saveTo?.call({
    'views': [
      for (final view in value)
        {'name': view.name, 'filters': view.filters.toJson()},
    ],
    'filters': remembered.toJson(),
  });
}

String? issueViewNameProblem(
  String name,
  List<IssueView> views, {
  String? renaming,
}) {
  final trimmed = name.trim();
  if (trimmed.isEmpty) return 'Enter a name for this view.';
  if (trimmed.characters.length > 80) return 'Use 80 characters or fewer.';
  final taken = views.any(
    (view) =>
        view.name != renaming &&
        view.name.toLowerCase() == trimmed.toLowerCase(),
  );
  return taken ? 'A view with this name already exists.' : null;
}

final issueViews = IssueViews();

final _hidden = RegExp(
  r'[\p{Cf}\p{Cc}\u{FE00}-\u{FE0F}\u{E0100}-\u{E01EF}]',
  unicode: true,
);

String escapeHidden(String text) => text.replaceAllMapped(
  _hidden,
  (match) =>
      '<U+${match[0]!.runes.first.toRadixString(16).toUpperCase().padLeft(4, '0')}>',
);

class const IssueViewNameDialog({
  super.key,
  required final String title,
  required final String initial,
  final String? renaming,
}) extends StatefulWidget {
  @override
  State<IssueViewNameDialog> createState() => _IssueViewNameDialogState();
}

class _IssueViewNameDialogState() extends State<IssueViewNameDialog> {
  late final _name = TextEditingController(text: widget.initial);
  String? _problem;

  @override
  void dispose() {
    _name.dispose();
    super.dispose();
  }

  void _save() {
    final problem = issueViewNameProblem(
      _name.text,
      issueViews.value,
      renaming: widget.renaming,
    );
    if (problem != null) return setState(() => _problem = problem);
    Navigator.of(context).pop(_name.text.trim());
  }

  @override
  Widget build(BuildContext context) => ActionDialog(
    title: widget.title,
    actions: [
      GhostButton(
        label: 'Cancel',
        onPressed: () => Navigator.of(context).pop(),
      ),
      PrimaryButton(label: 'Save', onPressed: _save),
    ],
    children: [
      Text(
        'Save your search, filters, and sort order on this device.',
        style: TextStyle(color: context.ws.textMuted),
      ),
      TextField(
        key: const Key('issue view name'),
        controller: _name,
        autofocus: true,
        onSubmitted: (_) => _save(),
        decoration: InputDecoration(
          labelText: 'View name',
          hintText: 'Issues Assigned to Me',
          errorText: _problem,
        ),
      ),
    ],
  );
}
