import 'dart:math' as math;

import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart' show Axis, IconData;

import '../random_hex.dart';
import '../terminal/thread_terminal.dart' show terminalNumber;
import '../theme/icons.dart';

enum PanelKind(final String label, final IconData icon, final String letter) {
  browser('Browser', LucideIcons.globe, 'B'),
  terminal('Terminal', LucideIcons.squareTerminal, 'T'),
  files('Files', LucideIcons.files, 'F'),
  diff('Diff', LucideIcons.fileDiff, 'D'),
  pullRequest('Pull request', LucideIcons.gitPullRequest, 'P'),
  linked('Linked items', LucideIcons.link, 'L'),
  subagents('Subagents', LucideIcons.bot, 'A'),
  sideChat('Side chat', LucideIcons.messagesSquare, 'S');

  bool get needsGit => this == diff || this == pullRequest;
}

@immutable
sealed class const PanelTab() {
  String get id;
  PanelKind get kind;
}

final class const SinglePanelTab(@override final PanelKind kind)
    extends PanelTab {
  @override
  String get id => kind.name;
}

final class const BrowserPanelTab(final String page) extends PanelTab {
  @override
  PanelKind get kind => .browser;

  @override
  String get id => 'browser/$page';
}

final class const ServerPanelTab(final String tab) extends PanelTab {
  @override
  PanelKind get kind => .browser;

  @override
  String get id => 'server/$tab';
}

final class const FilePanelTab(final String path, {final bool kept = true})
    extends PanelTab {
  String get name => path.substring(path.lastIndexOf('/') + 1);

  @override
  PanelKind get kind => .files;

  @override
  String get id => 'file/$path';
}

final class const ThreadPanelTab(
  final String thread, {
  final bool subagent = false,
}) extends PanelTab {
  @override
  PanelKind get kind => .sideChat;

  @override
  String get id => 'thread/$thread';
}

final class const LinkedThreadPanelTab(
  final String environment,
  final String thread,
) extends PanelTab {
  @override
  PanelKind get kind => .sideChat;

  @override
  String get id => 'linked/$environment/$thread';
}

final class const TerminalPanelTab(
  final String first,
  final List<String> terminals,
  final String active, {
  final Axis split = .horizontal,
}) extends PanelTab {
  TerminalPanelTab.of(String terminal) : this(terminal, [terminal], terminal);

  static const max = 4;

  bool get full => terminals.length >= max;

  @override
  PanelKind get kind => .terminal;

  @override
  String get id => 'terminal/$first';

  TerminalPanelTab activate(String terminal) =>
      TerminalPanelTab(first, terminals, terminal, split: split);

  TerminalPanelTab splitWith(String terminal, Axis split) =>
      TerminalPanelTab(first, [...terminals, terminal], terminal, split: split);

  TerminalPanelTab? without(String terminal) {
    final rest = [...terminals]..remove(terminal);
    if (rest.isEmpty) return null;
    final at = math.min(terminals.indexOf(terminal), rest.length - 1);
    return TerminalPanelTab(
      first,
      rest,
      active == terminal ? rest[at] : active,
      split: split,
    );
  }
}

class PanelTabs() extends ChangeNotifier {
  var _all = const <PanelTab>[];
  String? _active;
  var _shown = false;
  var _maximized = false;

  List<PanelTab> get all => _all;
  bool get shown => _shown;
  bool get maximized => _shown && _maximized;
  PanelTab? get active => of(_active);

  PanelTab? of(String? id) => _all.where((tab) => tab.id == id).firstOrNull;

  void _set({List<PanelTab>? all, String? active, bool shown = true}) {
    _all = .unmodifiable(all ?? _all);
    _active = active;
    _shown = shown;
    if (!shown) _maximized = false;
    notifyListeners();
  }

  void restore(
    List<PanelTab> all, {
    required String active,
    required bool shown,
    required bool maximized,
  }) {
    _maximized = maximized;
    _set(all: all, active: active, shown: shown);
  }

  void open(PanelTab tab) =>
      _set(all: of(tab.id) == null ? [..._all, tab] : null, active: tab.id);

  void select(String id) {
    if (of(id) == null || (_shown && _active == id)) return;
    _set(active: id);
  }

  void show() => _set(active: _active);

  void hide() => _set(active: _active, shown: false);

  void maximize(bool maximized) {
    _maximized = maximized;
    _set(active: _active, shown: _shown || maximized);
  }

  void openFile(String path, {bool kept = true}) {
    final file = FilePanelTab(path);
    final all = _all.where(
      (tab) => tab is! SinglePanelTab || tab.id != 'files',
    );
    final known = of(file.id);
    if (known is FilePanelTab) {
      final next = FilePanelTab(path, kept: kept || known.kept);
      return _set(
        all: [for (final tab in all) tab.id == next.id ? next : tab],
        active: next.id,
      );
    }
    final next = FilePanelTab(path, kept: kept);
    bool replaced(PanelTab tab) => !kept && tab is FilePanelTab && !tab.kept;
    _set(
      all: [
        for (final tab in all) replaced(tab) ? next : tab,
        if (!all.any(replaced)) next,
      ],
      active: next.id,
    );
  }

  void keep(String path) {
    if (of('file/$path') case FilePanelTab(kept: false)) {
      update(FilePanelTab(path));
    }
  }

  void update(PanelTab next) => _set(
    all: [for (final tab in _all) tab.id == next.id ? next : tab],
    active: _active,
    shown: _shown,
  );

  void close(Iterable<String> ids, {String? next}) {
    final closing = ids.toSet();
    final rest = [
      for (final tab in _all)
        if (!closing.contains(tab.id)) tab,
    ];
    if (rest.length == _all.length) return;
    var active = _active;
    if (closing.contains(active)) {
      final before = _all
          .takeWhile((tab) => tab.id != active)
          .where((tab) => !closing.contains(tab.id))
          .length;
      active = rest.any((tab) => tab.id == next)
          ? next
          : rest.isEmpty
          ? null
          : rest[math.min(before, rest.length - 1)].id;
    }
    _set(all: rest, active: active, shown: _shown && rest.isNotEmpty);
  }

  void move(String id, int to, [Set<String> picked = const {}]) {
    final from = _all.indexWhere((tab) => tab.id == id);
    if (from < 0 || from == to) return;
    final moving = [
      for (final tab in _all)
        if (picked.contains(id) ? picked.contains(tab.id) : tab.id == id)
          tab is FilePanelTab ? FilePanelTab(tab.path) : tab,
    ];
    final ids = {for (final tab in moving) tab.id};
    final all = [
      for (final tab in _all)
        if (!ids.contains(tab.id)) tab,
    ];
    final before = moving.indexWhere((tab) => tab.id == id);
    all.insertAll((to - before).clamp(0, all.length), moving);
    _set(all: all, active: _active, shown: _shown);
  }

  void listServers(Iterable<String> tabs, {String? opener}) {
    final listed = {for (final tab in tabs) ServerPanelTab(tab).id: tab};
    final gone = [
      for (final tab in _all)
        if (tab is ServerPanelTab && !listed.containsKey(tab.id)) tab.id,
    ];
    final added = [
      for (final MapEntry(:key, :value) in listed.entries)
        if (of(key) == null) ServerPanelTab(value),
    ];
    if (gone.isEmpty && added.isEmpty) return;
    final all = [
      for (final tab in _all)
        if (!gone.contains(tab.id)) tab,
      ...added,
    ];
    if (!gone.contains(_active)) {
      return _set(all: all, active: _active, shown: _shown);
    }
    final next =
        all
            .whereType<ServerPanelTab>()
            .where((tab) => tab.tab == opener)
            .firstOrNull ??
        all.where((tab) => tab.kind == .browser).firstOrNull ??
        all.firstOrNull;
    _set(all: all, active: next?.id, shown: _shown && next != null);
  }

  String freeTerminal() {
    final taken = {
      for (final tab in _all)
        if (tab is TerminalPanelTab) ...tab.terminals.map(terminalNumber),
    };
    var number = 1;
    while (taken.contains('$number')) {
      number++;
    }
    return 'term-$number';
  }

  String unseenTerminal() => '${freeTerminal()}-${randomUuid()}';
}
