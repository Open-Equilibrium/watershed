import 'package:flutter/widgets.dart' show Axis;

import '../browser/browser_engine.dart';
import '../browser/browser_pages.dart';
import '../browser/browser_profiles.dart';
import '../browser/browser_viewport.dart';
import '../session/panel_memory.dart';
import 'panel_tabs.dart';

SavedPanel? savedPanel(PanelTabs tabs, BrowserPages pages) {
  final kept = [
    for (final tab in tabs.all)
      if (tab is! BrowserPanelTab || pages.keeps(tab.page)) tab,
  ];
  return kept.isEmpty
      ? null
      : {
          'shown': tabs.shown,
          if (tabs.maximized) 'maximized': true,
          'active': kept.indexWhere((tab) => tab.id == tabs.active?.id),
          'tabs': [
            for (final tab in kept)
              {
                'kind': tab.kind.name,
                ...switch (tab) {
                  SinglePanelTab() => const {},
                  BrowserPanelTab(:final page) => _savedPage(pages, page),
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
                    if (tab.split == Axis.vertical) 'vertical': true,
                  },
                },
              },
          ],
        };
}

void restorePanel(
  PanelTabs tabs,
  SavedPanel saved,
  BrowserPages pages,
  BrowserProfiles profiles,
  String Function() newPage,
) {
  final restored = <PanelTab>[];
  String? active;
  for (final (index, json) in [...?(saved['tabs'] as List<Object?>?)].indexed) {
    final tab = json is SavedPanel
        ? _tabOf(json, pages, profiles, newPage)
        : null;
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

Map<String, Object?> _savedPage(BrowserPages pages, String page) {
  final memo = pages.memoOf(page);
  return {
    'url': ?memo?.url?.toString(),
    'zoom': ?memo?.zoom,
    if (memo?.viewport case final size?) 'viewport': viewportToJson(size),
    'appearance': ?memo?.appearance.name,
    'profile': ?memo?.profile,
    'reach': ?reachToJson(memo?.reach),
  };
}

PanelTab? _tabOf(
  SavedPanel json,
  BrowserPages pages,
  BrowserProfiles profiles,
  String Function() newPage,
) {
  switch (json) {
    case {'kind': 'browser', 'server': final String tab}:
      return ServerPanelTab(tab);
    case {'kind': 'browser'}:
      final profile = switch (json['profile']) {
        final String id => id,
        _ => BrowserProfile.standard.id,
      };
      if (!profiles.has(profile)) return null;
      final page = newPage();
      if (json['zoom'] case final num zoom
          when browserZoomLevels.contains(zoom)) {
        pages.park(page, (
          url: switch (json['url']) {
            final String url => Uri.tryParse(url),
            _ => null,
          },
          zoom: zoom.toDouble(),
          viewport: viewportFromJson(json['viewport']),
          appearance:
              BrowserAppearance.values.asNameMap()[json['appearance']] ??
              BrowserAppearance.system,
          muted: false,
          profile: profile,
          reach: reachFromJson(json['reach']),
        ));
      }
      return BrowserPanelTab(page);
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
        split: json['vertical'] == true ? Axis.vertical : Axis.horizontal,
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
