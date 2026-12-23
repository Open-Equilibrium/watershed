import 'package:flutter/foundation.dart';

import 'browser_profiles.dart';

const browserHistoryMax = 50;
const browserHistoryProjects = 20;
const browserRecentShown = 8;
const _maxUrl = 2048;
const _maxTitle = 512;

typedef BrowserVisit = ({Uri url, String? title, DateTime at, String profile});

class BrowserHistory extends ChangeNotifier {
  final _visits = <BrowserVisit>[];

  int get length => _visits.length;

  List<BrowserVisit> recent(String profile) => List.unmodifiable(
    _visits.where((visit) => visit.profile == profile).take(browserRecentShown),
  );

  void visit(Uri url, String? title, DateTime at, {required String profile}) {
    if (url.toString().length > _maxUrl) return;
    final shown = title == null || title.length <= _maxTitle
        ? title
        : title.substring(0, _maxTitle);
    bool same(BrowserVisit visit) =>
        visit.url == url && visit.profile == profile;
    final top = _visits.firstOrNull;
    if (top != null && same(top) && (shown == null || top.title == shown)) {
      return;
    }
    final known = _visits.where(same).firstOrNull;
    _visits
      ..removeWhere(same)
      ..insert(0, (
        url: url,
        title: shown ?? known?.title,
        at: at,
        profile: profile,
      ));
    if (_visits.length > browserHistoryMax) _visits.removeLast();
    notifyListeners();
  }

  void remove(BrowserVisit gone) =>
      _drop((visit) => visit.url == gone.url && visit.profile == gone.profile);

  void forget(String profile) => _drop((visit) => visit.profile == profile);

  void _drop(bool Function(BrowserVisit visit) gone) {
    final before = _visits.length;
    _visits.removeWhere(gone);
    if (_visits.length != before) notifyListeners();
  }

  List<Map<String, Object?>> toJson() => [
    for (final visit in _visits)
      {
        'url': visit.url.toString(),
        'title': ?visit.title,
        'at': visit.at.toUtc().toIso8601String(),
        'profile': visit.profile,
      },
  ];

  void _restore(Object? visits) {
    if (visits is! List) return;
    for (final visit in visits.whereType<Map<Object?, Object?>>()) {
      final url = switch (visit['url']) {
        final String text when text.length <= _maxUrl => Uri.tryParse(text),
        _ => null,
      };
      final at = switch (visit['at']) {
        final String text => DateTime.tryParse(text),
        _ => null,
      };
      if (url == null || at == null) continue;
      if (_visits.length >= browserHistoryMax) break;
      final title = switch (visit['title']) {
        final String text when text.length <= _maxTitle => text,
        _ => null,
      };
      final profile = switch (visit['profile']) {
        final String id => id,
        _ => BrowserProfile.standard.id,
      };
      _visits.add((url: url, title: title, at: at, profile: profile));
    }
  }
}

class BrowserHistories {
  final _byProject = <String, BrowserHistory>{};

  Future<void> Function(Map<String, Object?> json)? saveTo;

  BrowserHistory of(String project) {
    final history = _byProject.remove(project) ?? _create();
    _byProject[project] = history;
    _trim();
    return history;
  }

  BrowserHistory _create() => BrowserHistory()..addListener(_save);

  void _trim() {
    while (_byProject.length > browserHistoryProjects) {
      _byProject.remove(_byProject.keys.first)?.dispose();
    }
  }

  void forget(String profile) {
    for (final history in [..._byProject.values]) {
      history.forget(profile);
    }
  }

  void _save() => saveTo?.call(toJson());

  Map<String, Object?> toJson() => {
    'projects': [
      for (final MapEntry(:key, :value) in _byProject.entries)
        {'project': key, 'visits': value.toJson()},
    ],
  };

  void restore(Map<String, Object?>? json) {
    final projects = json?['projects'];
    if (projects is! List) return;
    for (final project in projects.whereType<Map<Object?, Object?>>()) {
      final name = project['project'];
      if (name is! String) continue;
      final history = _byProject.remove(name) ?? _create();
      history._restore(project['visits']);
      _byProject[name] = history;
    }
    _trim();
  }
}

final browserHistories = BrowserHistories();
