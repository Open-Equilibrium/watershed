import 'dart:convert';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../rust/api/source.dart';
import '../theme/theme.dart';

const _lists = {'labels', 'hidden'};

const _untold = {
  'state': 'open',
  'involvement': 'all',
  'draft': 'all',
  'review': 'all',
  'checks': 'all',
  'group': 'involvement',
  'query': '',
};

const _shared = {
  BridgeSourceList.pullRequests: {
    'state',
    'involvement',
    'draft',
    'review',
    'checks',
  },
  BridgeSourceList.issues: {'state', 'involvement', 'labels', 'assignee'},
};

BridgeSourceTabSetup setupWith(
  BridgeSourceTabSetup setup, {
  List<BridgeSourceFilter>? filters,
  ValueGetter<String?>? sort,
  List<String>? hidden,
}) => BridgeSourceTabSetup(
  filters: filters ?? setup.filters,
  sort: sort == null ? setup.sort : sort(),
  hidden: hidden ?? setup.hidden,
  order: setup.order,
);

BridgeSourceTabSetup setupForSource(
  BridgeSourceList kind,
  BridgeSourceTabSetup setup,
) => setupWith(
  setup,
  filters: [
    for (final filter in setup.filters)
      if (_shared[kind]!.contains(filter.field) &&
          (filter.value != 'all' || filter.field == 'state') &&
          utf8.encode(filter.value).length <= 64)
        filter,
  ].take(8).toList(),
);

Map<String, Object?> _told(BridgeSourceTabSetup setup) {
  final told = <String, Object?>{};
  for (final BridgeSourceFilter(:field, :value) in setup.filters) {
    if (_lists.contains(field)) {
      ((told[field] ??= <String>[]) as List<String>).add(value);
    } else if (_untold[field] != value) {
      told[field] = value;
    }
  }
  return {
    for (final field in told.keys.toList()..sort())
      field: switch (told[field]) {
        final List<String> values => values..sort(),
        final value => value,
      },
    'sort': ?setup.sort,
    'columns': [...setup.hidden]..sort(),
  };
}

BridgeSourceTabSetup _heard(
  BridgeSourceList kind,
  Object? json,
  List<String> hidden,
) {
  final told = json is Map ? json : const <Object?, Object?>{};
  List<String> strings(Object? value) => [
    if (value is List) ...value.whereType<String>(),
  ];
  return BridgeSourceTabSetup(
    filters: [
      for (final field in [
        ..._shared[kind]!,
        'hidden',
        'host',
        'group',
        'query',
      ])
        for (final value in switch (told[field]) {
          final String value when !_lists.contains(field) => [value],
          final List<Object?> values when _lists.contains(field) => strings(
            values,
          ),
          _ => const <String>[],
        })
          if (value.isNotEmpty && _untold[field] != value)
            BridgeSourceFilter(field: field, value: value),
    ],
    sort: switch (told['sort']) {
      final String sort when sort != 'updated' => sort,
      _ => null,
    },
    hidden: told['columns'] is List ? strings(told['columns']) : hidden,
    order: const [],
  );
}

typedef _Seed = ({
  List<String> hidden,
  String? sort,
  Map<String, (String field, String value)> views,
});

const Map<BridgeSourceList, _Seed> _seeds = {
  .pullRequests: (
    hidden: ['review', 'checks', 'thread', 'branch', 'labels', 'created'],
    sort: 'ready',
    views: {
      'Open': ('state', 'open'),
      'Reviewing': ('involvement', 'reviewing'),
      'Authored': ('involvement', 'authored'),
      'Closed': ('state', 'closed'),
    },
  ),
  .issues: (
    hidden: ['author', 'threads', 'created', 'closed'],
    sort: null,
    views: {
      'Open': ('state', 'open'),
      'Assigned to me': ('involvement', 'assigned'),
      'Opened by me': ('involvement', 'authored'),
      'Closed': ('state', 'closed'),
    },
  ),
};

class DeviceViews(final BridgeSourceList kind) extends ChangeNotifier {
  this {
    restore(null);
  }

  Future<void> Function(Map<String, Object?> json)? saveTo;
  var _views = const <BridgeSourceTab>[];
  late BridgeSourceTab _shown;

  List<BridgeSourceTab> get views => [
    for (final view in _views) view.id == _shown.id ? _shown : view,
  ];

  List<BridgeSourceTab> get saved => _views;

  String get chosen => _shown.id;

  BridgeSourceTab _view(String name, BridgeSourceTabSetup setup) =>
      BridgeSourceTab(id: name, list: kind, name: name, setup: setup);

  void restore(Map<String, Object?>? json) {
    final seed = _seeds[kind]!;
    final views = <String, BridgeSourceTab>{
      if (json?['seeded'] != true)
        for (final MapEntry(key: name, value: (field, value))
            in seed.views.entries)
          name: _view(
            name,
            BridgeSourceTabSetup(
              filters: [BridgeSourceFilter(field: field, value: value)],
              sort: seed.sort,
              hidden: seed.hidden,
              order: const [],
            ),
          ),
    };
    final own = <String>{};
    if (json?['views'] case final List<Object?> held) {
      for (final view in held.whereType<Map<Object?, Object?>>()) {
        if (view['name'] case final String name
            when name.trim().isNotEmpty && own.add(name)) {
          views[name] = _view(name, _heard(kind, view['filters'], seed.hidden));
        }
      }
    }
    if (views.isEmpty) {
      views['Open'] = _view('Open', _heard(kind, null, seed.hidden));
    }
    _views = [...views.values];
    final last = json?['filters'];
    if (last == null) {
      _shown = _views.first;
    } else {
      final setup = _heard(kind, last, seed.hidden);
      final of =
          views[json?['view']] ??
          _views.where((view) => _same(view.setup, setup)).firstOrNull ??
          _views.first;
      _shown = _view(of.name, setup);
    }
    notifyListeners();
  }

  static bool _same(BridgeSourceTabSetup a, BridgeSourceTabSetup b) =>
      jsonEncode(_told(a)) == jsonEncode(_told(b));

  bool drifted(BridgeSourceTab view) =>
      view.id == _shown.id &&
      _views.any(
        (held) => held.id == view.id && !_same(held.setup, _shown.setup),
      );

  Future<void> choose(String id) async {
    _shown = _views.firstWhere((view) => view.id == id);
    await _save();
  }

  Future<void> draft(String id, BridgeSourceTabSetup setup) async {
    _shown = _view(id, setup);
    await _save();
  }

  Future<void> keep() => _change([
    for (final view in _views) view.id == _shown.id ? _shown : view,
  ]);

  Future<void> add(String name, BridgeSourceTabSetup setup) {
    _shown = _view(name, setup);
    return _change([..._views, _shown]);
  }

  Future<void> rename(String id, String name) {
    if (_shown.id == id) _shown = _view(name, _shown.setup);
    return _change([
      for (final view in _views) view.id == id ? _view(name, view.setup) : view,
    ]);
  }

  Future<void> remove(String id) {
    final rest = [
      for (final view in _views)
        if (view.id != id) view,
    ];
    if (_shown.id == id) _shown = rest.first;
    return _change(rest);
  }

  Future<void> move(String id, String? after) {
    final moved = _views.firstWhere((view) => view.id == id);
    final rest = [
      for (final view in _views)
        if (view.id != id) view,
    ];
    return _change(
      rest..insert(rest.indexWhere((view) => view.id == after) + 1, moved),
    );
  }

  Future<void> _change(List<BridgeSourceTab> views) {
    _views = views;
    return _save();
  }

  Future<void> _save() async {
    notifyListeners();
    await saveTo?.call({
      'seeded': true,
      'views': [
        for (final view in _views)
          {'name': view.name, 'filters': _told(view.setup)},
      ],
      'view': _shown.name,
      'filters': _told(_shown.setup),
    });
  }
}

final pullRequestViews = DeviceViews(.pullRequests);
final issueViews = DeviceViews(.issues);

String? viewNameProblem(
  String name,
  Iterable<BridgeSourceTab> views, {
  String? renaming,
}) {
  final trimmed = name.trim();
  if (trimmed.isEmpty) return 'Enter a name for this view.';
  if (trimmed.characters.length > 80) return 'Use 80 characters or fewer.';
  final taken = views.any(
    (view) =>
        view.id != renaming && view.name.toLowerCase() == trimmed.toLowerCase(),
  );
  return taken ? 'A view with this name already exists.' : null;
}

class const ViewNameDialog({
  super.key,
  required final String kept,
  required final String? Function(String name) problemOf,
  final String initial = '',
}) extends StatefulWidget {
  @override
  State<ViewNameDialog> createState() => _ViewNameDialogState();
}

class _ViewNameDialogState() extends State<ViewNameDialog> {
  late final _name = TextEditingController(text: widget.initial);
  String? _problem;

  @override
  void dispose() {
    _name.dispose();
    super.dispose();
  }

  void _save() {
    final problem = widget.problemOf(_name.text);
    if (problem != null) return setState(() => _problem = problem);
    Navigator.of(context).pop(_name.text.trim());
  }

  @override
  Widget build(BuildContext context) => ActionDialog(
    title: 'Save current view',
    actions: [
      GhostButton(
        label: 'Cancel',
        onPressed: () => Navigator.of(context).pop(),
      ),
      PrimaryButton(label: 'Save', onPressed: _save),
    ],
    children: [
      Text(widget.kept, style: TextStyle(color: context.ws.textMuted)),
      TextField(
        key: const Key('view name to save'),
        controller: _name,
        autofocus: true,
        onSubmitted: (_) => _save(),
        decoration: InputDecoration(
          labelText: 'View name',
          errorText: _problem,
        ),
      ),
    ],
  );
}
