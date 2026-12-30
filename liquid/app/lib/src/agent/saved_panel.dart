import '../session/panel_memory.dart';
import 'panel_tabs.dart';

SavedPanel? savedPanel(PanelTabs tabs) {
  final all = tabs.all;
  return all.isEmpty
      ? null
      : {
          'shown': tabs.shown,
          if (tabs.maximized) 'maximized': true,
          'active': all.indexWhere((tab) => tab.id == tabs.active?.id),
          'tabs': [
            for (final tab in all)
              {
                'kind': tab.kind.name,
                ...switch (tab) {
                  SinglePanelTab() => const {},
                  ServerPanelTab(:final tab) => {'server': tab},
                  FilePanelTab(:final path, :final kept) => {
                    'path': path,
                    if (!kept) 'preview': true,
                  },
                  ThreadPanelTab(:final thread, :final subagent) => {
                    'thread': thread,
                    if (subagent) 'subagent': true,
                  },
                  LinkedThreadPanelTab(:final environment, :final thread) => {
                    'thread': thread,
                    'environment': environment,
                  },
                  TerminalPanelTab() => {
                    'first': tab.first,
                    'terminals': tab.terminals,
                    'active': tab.active,
                    if (tab.split == .vertical) 'vertical': true,
                  },
                },
              },
          ],
        };
}

void restorePanel(PanelTabs tabs, SavedPanel saved) {
  final restored = <PanelTab>[];
  String? active;
  for (final (index, json) in [...?(saved['tabs'] as List<Object?>?)].indexed) {
    final tab = json is SavedPanel ? _tabOf(json) : null;
    if (tab == null || restored.any((other) => other.id == tab.id)) continue;
    restored.add(tab);
    if (index == saved['active']) active = tab.id;
  }
  if (restored.isEmpty) return;
  tabs.restore(
    restored,
    active: active ?? restored.last.id,
    shown: saved['shown'] == true,
    maximized: saved['maximized'] == true,
  );
}

PanelTab? _tabOf(SavedPanel json) {
  switch (json) {
    case {'kind': 'browser', 'server': final String tab}:
      return ServerPanelTab(tab);
    case {'kind': 'files', 'path': final String path}:
      return FilePanelTab(path, kept: json['preview'] != true);
    case {
      'kind': 'sideChat',
      'thread': final String thread,
      'environment': final String environment,
    }:
      return LinkedThreadPanelTab(environment, thread);
    case {'kind': 'sideChat', 'thread': final String thread}:
      return ThreadPanelTab(thread, subagent: json['subagent'] == true);
    case {
      'kind': 'terminal',
      'first': final String first,
      'terminals': final List<Object?> listed,
    }:
      final terminals = {...listed.whereType<String>()}.toList();
      if (terminals.isEmpty) return null;
      final active = json['active'];
      return TerminalPanelTab(
        first,
        terminals,
        terminals.contains(active) ? active! as String : terminals.last,
        split: json['vertical'] == true ? .vertical : .horizontal,
      );
  }
  return switch (PanelKind.values.asNameMap()[json['kind']]) {
    null ||
    PanelKind.browser ||
    PanelKind.terminal ||
    PanelKind.sideChat => null,
    final kind => SinglePanelTab(kind),
  };
}
