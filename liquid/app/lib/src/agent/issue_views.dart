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
  });

  factory IssueFilters.fromJson(Map<String, Object?> json) => IssueFilters(
    state: json['state'] as String? ?? 'open',
    involvement: json['involvement'] as String? ?? 'all',
    labels: [...?(json['labels'] as List?)?.whereType<String>()],
    assignee: json['assignee'] as String?,
    sort: json['sort'] as String? ?? 'updated',
    hidden: [...?(json['hidden'] as List?)?.whereType<String>()],
    query: json['query'] as String? ?? '',
  );

  final String state;
  final String involvement;
  final List<String> labels;
  final String? assignee;
  final String sort;
  final List<String> hidden;
  final String query;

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
  }) => IssueFilters(
    state: state ?? this.state,
    involvement: involvement ?? this.involvement,
    labels: labels ?? this.labels,
    assignee: assignee == null ? this.assignee : assignee(),
    sort: sort ?? this.sort,
    hidden: hidden ?? this.hidden,
    query: query ?? this.query,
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
        for (final view in views.whereType<Map<String, Object?>>())
          if (view['name'] case final String name)
            (
              name: name,
              filters: IssueFilters.fromJson(
                (view['filters'] as Map?)?.cast<String, Object?>() ?? const {},
              ),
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
