import 'package:flutter/widgets.dart';

import '../../rust/api/source.dart';
import '../../session/session_state.dart';
import '../../theme/icons.dart';
import '../../workspace/explorer.dart' show untitled;
import '../../workspace/lookup.dart';
import '../../workspace/source_kind.dart';
import '../../workspace/workspace_state.dart';
import 'tab_place.dart';

const _titleRunes = 200;

@immutable
class TabLabel {
  const TabLabel(this.title, this.glyph, {this.icon = '', this.agent});

  factory TabLabel.kept(TabPlace place, Map<String, Object?> kept) => TabLabel(
    switch (kept['name']) {
      final String name when name.isNotEmpty => name,
      _ => _fallback(place).title,
    },
    _fallback(place).glyph,
    icon: switch (kept['icon']) {
      final String icon => icon,
      _ => '',
    },
  );

  static const none = TabLabel('', LucideIcons.file);

  final String title;
  final IconData glyph;
  final String icon;
  final String? agent;

  Map<String, Object?> get kept => {
    'name': String.fromCharCodes(title.runes.take(_titleRunes)),
    if (icon.isNotEmpty && agent == null) 'icon': icon,
  };

  static TabLabel _fallback(TabPlace place) => switch (place) {
    NewPlace() => const TabLabel('New tab', LucideIcons.plus),
    ThreadPlace(agent: true) => const TabLabel('New agent', LucideIcons.bot),
    ThreadPlace(:final tide) => TabLabel('New thread', _threadGlyph(tide)),
    PagePlace(:final open) => switch (open) {
      OpenPage(table: _?) => const TabLabel(untitled, LucideIcons.table),
      OpenPage(app: _?, :final title) => TabLabel(
        titled(title),
        LucideIcons.appWindow,
      ),
      OpenPage(:final list?) => TabLabel(
        sourceListName(list),
        sourceListIcon(list),
      ),
      OpenPage(source: _?, :final inside) => TabLabel(
        inside.split('/').last,
        sourceIcon(inside, folder: !inside.contains('.')),
      ),
      _ => const TabLabel(untitled, LucideIcons.file),
    },
  };

  static IconData _threadGlyph(bool tide) =>
      tide ? LucideIcons.sparkles : LucideIcons.messagesSquare;

  static TabLabel? of(
    TabPlace place, {
    required SessionState? session,
    required WorkspaceState? workspace,
  }) => switch (place) {
    NewPlace() => _fallback(place),
    final ThreadPlace place => _thread(place, session!),
    PagePlace(:final open) => _page(place, open, workspace!),
  };

  static TabLabel? _page(
    TabPlace place,
    OpenPage open,
    WorkspaceState workspace,
  ) {
    final fallback = _fallback(place);
    if (open.table case final id?) {
      final table = workspace.tables.value.byId(id);
      return table == null
          ? null
          : TabLabel(titled(table.name), fallback.glyph, icon: table.icon);
    }
    if (open.app case final id?) {
      for (final app in workspace.apps.value) {
        if (app.id == id) return TabLabel(titled(app.name), fallback.glyph);
      }
      return null;
    }
    if (open.source case final id?) {
      final source = workspace.sources(open.area).value.byId(id);
      if (source == null) return null;
      if (open.list != null) {
        final name = source.repository?.name ?? source.name;
        return TabLabel('${fallback.title} · $name', fallback.glyph);
      }
      if (open.inside.isNotEmpty) return fallback;
      return TabLabel(
        source.name,
        sourceIcon(source.name, folder: source.kind == BridgeSourceKind.folder),
      );
    }
    if (open.rowOf != null) {
      final place = workspace.rowPages[open.page];
      return place == null
          ? null
          : TabLabel(titled(place.title), fallback.glyph);
    }
    final page = workspace.pages(open.area).value.byId(open.page);
    return page == null
        ? null
        : TabLabel(
            titled(page.title),
            page.template ? LucideIcons.filePlus : fallback.glyph,
            icon: page.icon,
          );
  }

  static TabLabel? _thread(ThreadPlace place, SessionState session) {
    final fallback = _fallback(place);
    if (place.agent || place.key == null) return fallback;
    final live = session.thread;
    final shown = live.key == place.key ? live : null;
    final host =
        shown?.host ??
        switch (place.key!.environment) {
          final environment? => session.hostIn(environment)?.host,
          null => null,
        };
    final hosted = session.agents.on(
      host,
      (agent) => agent.threads.contains(place.key!.thread),
    );
    if (hosted != null && host != null) {
      final agent = hosted.agent;
      return TabLabel(
        agent.named ? agent.title : 'New agent',
        LucideIcons.bot,
        icon: agent.named ? agent.icon : '',
        agent: agent.named ? agent.title : '',
      );
    }
    final title =
        shown?.sessionTitle.value ??
        session.listedThread(place.key!.thread, host)?.thread.title;
    if (title != null && title.isNotEmpty) {
      return TabLabel(title, fallback.glyph);
    }
    return place.draft ? fallback : null;
  }

  @override
  bool operator ==(Object other) =>
      other is TabLabel &&
      other.title == title &&
      other.glyph == glyph &&
      other.icon == icon &&
      other.agent == agent;

  @override
  int get hashCode => Object.hash(title, glyph, icon, agent);
}
