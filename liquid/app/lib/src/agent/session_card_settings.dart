import 'package:flutter/foundation.dart';

import '../settings_file.dart';

enum CardItem(
  final String id,
  final String label, {
  final bool shownByDefault = true,
}) {
  workspace('workspace', 'Environment and worktree'),
  openIn('openIn', 'Open in editor'),
  scripts('scripts', 'Project scripts'),
  branch('branch', 'Branch and pull request'),
  gitActions('gitActions', 'Git actions'),
  changes('changes', 'Changes'),
  servers('servers', 'Servers'),
  automations('automations', 'Automations'),
  lineage('lineage', 'Lineage'),
  sideChats('sideChats', 'Side chats'),
  statistics('figures', 'Statistics'),
  usage('usage', 'Usage limits', shownByDefault: false),
  context('context', 'Context window', shownByDefault: false),
  machineLoad('machineLoad', 'Machine load', shownByDefault: false),
}

const defaultCardOrder = [
  'workspace',
  'openIn',
  'scripts',
  'branch',
  'gitActions',
  'repositories',
  'changes',
  'servers',
  'agent',
  'automations',
  'lineage',
  'sideChats',
  'figures',
  'usage',
  'context',
  'machineLoad',
];

List<String> resolveCardOrder(List<String> saved) {
  final order = [
    for (final id in {...saved})
      if (defaultCardOrder.contains(id)) id,
  ];
  for (final (index, id) in defaultCardOrder.indexed) {
    if (order.contains(id)) continue;
    final previous = index == 0 ? null : defaultCardOrder[index - 1];
    order.insert(previous == null ? 0 : order.indexOf(previous) + 1, id);
  }
  return order;
}

@immutable
class const SessionCardSettings({
  final Set<CardItem> hidden = const {},
  final Set<CardItem> shown = const {},
  final List<String> order = const [],
  final String? editor,
}) {
  factory SessionCardSettings.fromJson(Map<String, Object?> json) {
    final items = {for (final item in CardItem.values) item.id: item};
    Set<CardItem> listed(String key, {required bool shownByDefault}) => {
      if (json[key] case final List<Object?> ids)
        for (final id in ids)
          if (items[id] case final item?
              when item.shownByDefault == shownByDefault)
            item,
    };
    return SessionCardSettings(
      hidden: listed('hidden', shownByDefault: true),
      shown: listed('shown', shownByDefault: false),
      order: [
        if (json['order'] case final List<Object?> ids)
          for (final id in ids)
            if (id is String && defaultCardOrder.contains(id)) id,
      ],
      editor: json['editor'] is String ? json['editor'] as String : null,
    );
  }

  bool get isDefault => hidden.isEmpty && shown.isEmpty && order.isEmpty;

  SessionCardSettings withOrder(List<String> order) => SessionCardSettings(
    hidden: hidden,
    shown: shown,
    order: order,
    editor: editor,
  );

  SessionCardSettings withEditor(String editor) => SessionCardSettings(
    hidden: hidden,
    shown: shown,
    order: order,
    editor: editor,
  );

  bool shows(CardItem item) =>
      item.shownByDefault ? !hidden.contains(item) : shown.contains(item);

  SessionCardSettings withItem(CardItem item, bool visible) =>
      item.shownByDefault
      ? SessionCardSettings(
          hidden: visible ? hidden.difference({item}) : {...hidden, item},
          shown: shown,
          order: order,
          editor: editor,
        )
      : SessionCardSettings(
          hidden: hidden,
          shown: visible ? {...shown, item} : shown.difference({item}),
          order: order,
          editor: editor,
        );

  Map<String, Object?> toJson() => {
    'hidden': [
      for (final item in CardItem.values)
        if (hidden.contains(item)) item.id,
    ],
    'shown': [
      for (final item in CardItem.values)
        if (shown.contains(item)) item.id,
    ],
    'order': order,
    'editor': ?editor,
  };
}

class SessionCardSettingsController([
  SessionCardSettings value = const SessionCardSettings(),
  SettingsFile? file,
]) extends SavedSettings<SessionCardSettings> {
  this
    : super(
        value,
        file == null ? null : (settings) => file.save(settings.toJson()),
        'the thread details settings',
      );

  static Future<SessionCardSettingsController> load(SettingsFile file) async {
    final json = await file.load();
    return SessionCardSettingsController(
      json == null ? const SessionCardSettings() : .fromJson(json),
      file,
    );
  }
}
