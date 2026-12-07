import 'package:flutter/foundation.dart';

import '../settings_file.dart';

enum CardItem {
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
  machineLoad('machineLoad', 'Machine load', shownByDefault: false);

  const CardItem(this.id, this.label, {this.shownByDefault = true});

  final String id;

  final String label;

  final bool shownByDefault;
}

/// Every block of the thread details card in its default order. The agent's section is one block
/// too, though it is not a choice in the menu.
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

/// The saved order first; a block it never mentions keeps its default neighbour before it.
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
class SessionCardSettings {
  const SessionCardSettings({
    this.hidden = const {},
    this.shown = const {},
    this.order = const [],
    this.editor,
  });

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

  final Set<CardItem> hidden;
  final Set<CardItem> shown;

  /// The blocks in the order the person set; empty means the default order.
  final List<String> order;

  /// The editor the person chose under Open in editor, by T3's editor id.
  final String? editor;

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

class SessionCardSettingsController extends SavedSettings<SessionCardSettings> {
  SessionCardSettingsController([
    SessionCardSettings value = const SessionCardSettings(),
    SettingsFile? file,
  ]) : super(
         value,
         file == null ? null : (settings) => file.save(settings.toJson()),
         'the thread details settings',
       );

  static Future<SessionCardSettingsController> load(SettingsFile file) async {
    final json = await file.load();
    return SessionCardSettingsController(
      json == null
          ? const SessionCardSettings()
          : SessionCardSettings.fromJson(json),
      file,
    );
  }
}
