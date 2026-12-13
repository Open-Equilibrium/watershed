import 'dart:convert';

import 'package:flutter/foundation.dart';

import '../rust/api/git.dart';

@immutable
class IssueFilters {
  const IssueFilters({
    this.state = 'open',
    this.involvement = 'all',
    this.labels = const [],
    this.assignee,
    this.sort = 'updated',
    this.hidden = const [],
    this.query = '',
    this.shown = const {},
  });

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
    );
  }

  final String state;
  final String involvement;
  final List<String> labels;
  final String? assignee;
  final String sort;
  final List<String> hidden;
  final String query;
  final Map<String, String> shown;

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
  }) => IssueFilters(
    state: state ?? this.state,
    involvement: involvement ?? this.involvement,
    labels: labels ?? this.labels,
    assignee: assignee == null ? this.assignee : assignee(),
    sort: sort ?? this.sort,
    hidden: hidden ?? this.hidden,
    query: query ?? this.query,
    shown: {...this.shown, ...?shown},
  );

  BridgeIssueQuery get bridgeQuery => BridgeIssueQuery(
    state: state,
    involvement: involvement,
    query: query.isEmpty ? null : query,
    labels: labels,
    assignee: assignee,
    sort: sort == 'updated' ? null : sort,
    hiddenProjects: hidden,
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
  };

  @override
  bool operator ==(Object other) =>
      other is IssueFilters &&
      jsonEncode(other.toJson()) == jsonEncode(toJson());

  @override
  int get hashCode => jsonEncode(toJson()).hashCode;
}

typedef IssueView = ({String name, IssueFilters filters});

class IssueViews extends ValueNotifier<List<IssueView>> {
  IssueViews() : super(const []);

  Future<void> Function(Map<String, Object?> json)? saveTo;

  void restore(Map<String, Object?>? json) {
    final views = json?['views'];
    value = [
      if (views is List)
        for (final view in views.whereType<Map<Object?, Object?>>())
          if (view['name'] case final String name)
            (
              name: name,
              filters: IssueFilters.fromJson(switch (view['filters']) {
                final Map<Object?, Object?> map => {
                  for (final MapEntry(:key, :value) in map.entries)
                    if (key case final String name) name: value,
                },
                _ => const {},
              }),
            ),
    ];
  }

  Future<void> change(List<IssueView> views) async {
    value = views;
    await saveTo?.call({
      'views': [
        for (final view in views)
          {'name': view.name, 'filters': view.filters.toJson()},
      ],
    });
  }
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
