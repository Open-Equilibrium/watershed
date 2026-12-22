import 'dart:async';
import 'dart:io';

import 'package:file_selector/file_selector.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';

import '../random_hex.dart';
import '../rust/api/automation.dart';
import '../rust/api/calculation.dart';
import '../rust/api/chart.dart';
import '../rust/api/conversation.dart';
import '../rust/api/database.dart';
import '../rust/api/replica.dart';
import '../rust/api/role.dart';
import '../rust/api/section.dart';
import '../rust/api/source.dart';
import '../rust/api/templates.dart';
import '../settings_file.dart';
import '../rust/api/drawing.dart';
import '../rust/api/history.dart';
import '../rust/api/workspace.dart';
import '../session/session_state.dart';
import 'agent_work.dart';
import 'follow.dart';
import 'kept_tabs.dart';
import 'page_views.dart';
import 'pending_setup.dart';
import 'repository_rows.dart';
import 'row_agents.dart';
import 'unsaved_pages.dart';
import 'workspace_templates.dart';

const window = 500;

typedef Reveal = ({String page, String block, bool caret});

typedef NoticeSink = void Function(
  NoticeLevel level,
  String text, {
  VoidCallback? undo,
  VoidCallback? open,
});

typedef HistoryShown = ({String? block, String name, String? page});

String newId() => randomHex(16);

BridgeMutation mutation(
  BridgeMutationKind kind, {
  String? area,
  String? page,
  String? parent,
  String? block,
  String? view,
  String? id,
  String? after,
  bool last = false,
  String? text,
  int at = 0,
  int delete = 0,
  List<BridgeSectionEdit> edits = const [],
  String? field,
  String? row,
  String? option,
  BridgeNumberFormat? format,
  BridgeGroupUnit? groupUnit,
  List<String>? cardFields,
  BridgeFieldKind? fieldKind,
  String? link,
  int color = 0,
  BridgeCell? cell,
  List<BridgeSort> sorts = const [],
  List<BridgeFilter> filters = const [],
  String? tab,
  BridgeTile? tile,
  String? lastView,
  BridgeLayout layout = BridgeLayout.table,
  List<BridgeTab> tabs = const [],
  String? mediaType,
  String? attachment,
  BridgeDrawingStyle? drawingStyle,
  BridgeDrawingEdit? drawing,
  String? line,
  BridgeLineSetup? lineSetup,
  BridgeTotal? total,
  BridgeChartSetup? chart,
  String? automation,
  BridgeAutomationSetup? automationSetup,
  bool on = false,
  String? path,
  int version = 0,
  bool confirm = false,
  String? role,
  String? agent,
  BridgeRoleSetup? roleSetup,
  List<String> roles = const [],
  String? template,
  BridgeCopied? copied,
  String? source,
  String? table,
  BridgeConversationThread? conversation,
  int? height,
}) => BridgeMutation(
  kind: kind,
  area: area,
  page: page,
  parent: parent,
  block: block,
  view: view,
  id: id,
  after: after,
  last: last,
  text: text,
  at: at,
  delete: delete,
  edits: edits,
  field: field,
  row: row,
  option: option,
  format: format,
  groupUnit: groupUnit,
  cardFields: cardFields,
  fieldKind: fieldKind,
  link: link,
  color: color,
  cell: cell,
  sorts: sorts,
  filters: filters,
  tab: tab,
  tile: tile,
  lastView: lastView,
  layout: layout,
  tabs: tabs,
  mediaType: mediaType,
  attachment: attachment,
  drawingStyle: drawingStyle,
  drawing: drawing,
  line: line,
  lineSetup: lineSetup,
  total: total,
  chart: chart,
  automation: automation,
  automationSetup: automationSetup,
  on_: on,
  path: path,
  version: version,
  confirm: confirm,
  role: role,
  agent: agent,
  roleSetup: roleSetup,
  roles: roles,
  template: template,
  copied: copied,
  source: source,
  table: table,
  conversation: conversation,
  height: height,
);

BridgeQuery query(
  BridgeQueryKind kind, {
  String? area,
  String? page,
  String? block,
  int start = 0,
  int limit = window,
  String? field,
  List<BridgeSort> sorts = const [],
  List<BridgeFilter> filters = const [],
  BridgeFilter? within,
  String? search,
  List<BridgeFieldTotal> totals = const [],
  BridgeGroupUnit? groupUnit,
}) => BridgeQuery(
  kind: kind,
  area: area,
  page: page,
  block: block,
  start: start,
  limit: limit,
  field: field,
  sorts: sorts,
  filters: filters,
  within: within,
  groupUnit: groupUnit,
  search: search,
  totals: totals,
);

typedef CopiedView = ({
  String text,
  int? change,
  String table,
  String title,
  List<BridgeTab> tabs,
});

typedef CopiedBlock = ({String text, int? change, String page, String view});

bool unreported(Object _) => false;

class EditChain {
  Object? refused;
}

@immutable
class OpenPage {
  const OpenPage(this.area, this.page, {this.fresh = false})
    : table = null,
      row = null,
      rowReveal = null,
      source = null,
      inside = '',
      list = null,
      tab = null,
      app = null,
      title = '',
      review = false,
      peek = null;

  const OpenPage.table(String this.table, {this.row, this.rowReveal})
    : area = '',
      page = '',
      fresh = false,
      source = null,
      inside = '',
      list = null,
      tab = null,
      app = null,
      title = '',
      review = false,
      peek = null;

  const OpenPage.source(this.area, String this.source, {this.inside = ''})
    : page = '',
      fresh = false,
      table = null,
      row = null,
      rowReveal = null,
      list = null,
      tab = null,
      app = null,
      title = '',
      review = false,
      peek = null;

  const OpenPage.repository(
    this.area,
    String this.source,
    BridgeSourceList this.list, {
    this.peek,
    this.tab,
  }) : page = '',
       fresh = false,
       table = null,
       row = null,
       rowReveal = null,
       inside = '',
       app = null,
       title = '',
       review = false;

  const OpenPage.app(this.page, this.app, this.title, {this.review = false})
    : area = '',
      fresh = false,
      table = null,
      row = null,
      rowReveal = null,
      source = null,
      inside = '',
      list = null,
      peek = null,
      tab = null;

  factory OpenPage.ofSource(
    String area,
    String source,
    BridgeSourceKind kind,
  ) => kind == BridgeSourceKind.repository
      ? OpenPage.repository(area, source, BridgeSourceList.pullRequests)
      : OpenPage.source(area, source);

  final String area;
  final String page;

  final bool fresh;

  final bool review;

  final String? table;

  final String? row;

  final int? rowReveal;

  final String? source;

  final String inside;

  final BridgeSourceList? list;

  final RepositoryRow? peek;

  final String? tab;

  final String? app;

  final String title;

  bool get reveals => rowReveal != null || peek != null || tab != null;
}

abstract final class SourcePlatform {
  static Future<List<String>> Function({bool multiple}) pick =
      ({bool multiple = false}) async {
        if (Platform.isMacOS) {
          return await const MethodChannel('liquid/open')
                  .invokeListMethod<String>('pick', {'multiple': multiple}) ??
              const [];
        }
        if (multiple) return [for (final file in await openFiles()) file.path];
        return [if (await openFile() case final file?) file.path];
      };

  static Future<String?> Function() pickFolder = getDirectoryPath;

  static Stream<void> Function(String path) watch = (path) {
    try {
      return switch (FileSystemEntity.typeSync(path)) {
        FileSystemEntityType.directory => Directory(
          path,
        ).watch(recursive: true),
        FileSystemEntityType.notFound => const Stream.empty(),
        _ => File(path).parent.watch().where(
          (event) =>
              event.path == path ||
              (event is FileSystemMoveEvent && event.destination == path),
        ),
      };
    } on FileSystemException {
      return const Stream.empty();
    }
  };
}

class _Reread {
  _Reread(this._read);

  final Future<void> Function() _read;
  Future<void>? _reading;
  bool _again = false;

  Future<void> call() {
    if (_reading case final reading?) {
      _again = true;
      return reading;
    }
    return _reading = _loop();
  }

  Future<void> _loop() async {
    try {
      do {
        _again = false;
        await _read();
      } while (_again);
    } finally {
      _reading = null;
    }
  }
}

class WorkspaceState {
  CopiedView? copiedView;

  CopiedBlock? copiedBlock;

  WorkspaceState(this.workspace, {this.layout});

  final LiquidWorkspace workspace;

  String get builtInAgent => workspace.builtInAgent();

  final SettingsFile? layout;

  final folded = ValueNotifier<Set<String>>(const {});

  Future<void> _loadLayout() async {
    final json = await layout?.load();
    if (json?['folded'] case final List<Object?> folded) {
      this.folded.value = {...folded.whereType<String>()};
    }
  }

  void toggleFold(String section) {
    final folded = {...this.folded.value};
    if (!folded.remove(section)) folded.add(section);
    this.folded.value = folded;
    final layout = this.layout;
    if (layout == null) return;
    final json = {'folded': folded.toList()};
    _layoutSaving = _layoutSaving
        .then((_) => layout.save(json))
        .then<void>((_) {}, onError: (Object _) {});
  }

  Future<void> _layoutSaving = Future.value();

  @visibleForTesting
  Future<void> get layoutSaved => _layoutSaving;

  final areas = ValueNotifier<List<BridgeArea>>(const []);

  final named = ValueNotifier<({String name, String icon})>((
    name: '',
    icon: '',
  ));

  final tables = ValueNotifier<List<BridgeTable>>(const []);
  bool tablesRead = false;

  final automations = ValueNotifier<List<BridgeWorkspaceAutomation>>(const []);

  final starts = ValueNotifier<List<BridgeStart>>(const []);

  RowAgents? rowAgents;

  late final templates = WorkspaceTemplates(this);

  void Function([String? automation])? showAutomation;

  Future<void> _readStarts() async {
    final read = await workspace.starts();
    if (!_disposed) starts.value = read;
  }

  final roles = ValueNotifier<List<BridgeRole>>(const []);

  final agentRoles = ValueNotifier<List<BridgeAgentRole>>(const []);

  final apps = ValueNotifier<List<BridgeAppEntry>>(const []);
  bool appsRead = false;
  late final agentWork = AgentWork(this);
  final _summaries = <String, Future<BridgeApp>>{};

  final pageHistory = ValueNotifier<String?>(null);
  final history = ValueNotifier<HistoryShown?>(null);
  final reviews = ValueNotifier<List<BridgePending>>(const []);

  Future<void> _readReviews() async {
    final read = await workspace.toReview();
    if (!_disposed) reviews.value = read;
  }

  Future<void> keep(List<String> actions) => track(_keep(actions));

  Future<void> _keep(List<String> actions) async {
    await settled;
    try {
      await workspace.keep(actions: actions);
    } on Object catch (error) {
      report('Liquid did not keep this: $error');
    }
  }

  Future<BridgeReverted?> revertChanges(
    List<String> actions, {
    bool explain = true,
  }) => track(_revertChanges(actions, explain));

  Future<BridgeReverted?> _revertChanges(
    List<String> actions,
    bool explain,
  ) async {
    await settled;
    final BridgeReverted reverted;
    try {
      reverted = await edited(workspace.revert(actions: actions));
    } on Object catch (error) {
      report('Liquid did not revert this: $error');
      return null;
    }
    if (reverted.purged) {
      report('Its content was deleted for good, so it cannot be reverted.');
    } else if (reverted.conflict && explain) {
      reportConflict(reverted);
    } else if (!reverted.conflict) {
      rowAgents?.reverted(actions);
    }
    return reverted;
  }

  void reportConflict(BridgeReverted reverted) =>
      report(switch (reverted.laterTitle) {
        final title? =>
          'It cannot be reverted cleanly: “$title” changed it later. '
              'History can restore a version of the Page.',
        null =>
          'It cannot be reverted cleanly: a later change touched the same '
              'thing. History can restore a version of the Page.',
      });

  Future<void> purge(
    String what, {
    String? page,
    String? table,
    String? source,
  }) async {
    try {
      final held = await workspace.purge(
        page: page,
        table: table,
        source: source,
      );
      if (held == null) return;
      report(
        'Liquid deleted $what, but the database log on this device still holds '
        'the content. Quit and reopen Liquid to clear the log: $held',
      );
    } on Object catch (error) {
      report('Liquid did not delete $what: $error');
    }
  }

  final edits = ValueNotifier<int>(0);

  Future<T> edited<T>(Future<T> change) async {
    final done = await change;
    if (!_disposed) edits.value++;
    return done;
  }

  Future<void> undo() => track(_revise(workspace.undo, 'undo'));

  Future<void> redo() => track(_revise(() => edited(workspace.redo()), 'redo'));

  Future<void> _revise(Future<bool> Function() revise, String what) async {
    await settled;
    try {
      await revise();
    } on Object catch (error) {
      report('Liquid did not $what this: $error');
    }
  }

  Future<Map<String, BridgeAllows>> allowsOn(String table) async {
    final answer = await read(query(BridgeQueryKind.allows, block: table));
    return {for (final kept in answer.allows) kept.role: kept.allows};
  }

  String roleName(String role) =>
      roles.value.where((kept) => kept.id == role).firstOrNull?.setup.name ??
      'a deleted Role';

  void ran(List<BridgeRan> ran) {
    for (final run in ran) {
      if (run.failure case final failure?) {
        _notify(NoticeLevel.error, '“${run.name}” did not run: $failure');
      } else {
        for (final text in run.notices) {
          _notify(NoticeLevel.warning, text);
        }
      }
    }
  }

  Future<void> press(String table, String row, String field) =>
      track(_press(table, row, field));

  Future<void> _press(String table, String row, String field) async {
    if (_switchedOff(table, field) case final off?) {
      return showAutomation?.call(off);
    }
    await settled;
    try {
      ran(await edited(workspace.press(table: table, row: row, field: field)));
    } on Object catch (error) {
      report('Liquid did not run this button: $error');
    }
  }

  String? _switchedOff(String table, String field) {
    final started = automations.value.where((automation) {
      final trigger = automation.setup.trigger;
      return trigger?.kind == BridgeTriggerKind.clicked &&
          trigger?.table == table &&
          trigger?.field == field;
    });
    return started.any((automation) => automation.on_)
        ? null
        : started.firstOrNull?.id;
  }

  Future<void> testAutomation(String automation) =>
      track(_tested(() => workspace.test(automation: automation)));

  Future<void> _tested(Future<BridgeRan> Function() test) async {
    await settled;
    try {
      ran([await test()]);
    } on Object catch (error) {
      report('Liquid did not test this Automation: $error');
    }
  }

  Future<void> testWithoutAgent(String automation) =>
      track(_tested(() => workspace.testWithoutAgent(automation: automation)));

  final open = ValueNotifier<OpenPage?>(null);

  late final unsaved = UnsavedPages(this);

  late final keptTabs = KeptTabs(workspace);

  void Function(VoidCallback open)? openAside;

  bool Function()? closeOpen;

  void openNew(VoidCallback show) =>
      openAside == null ? show() : openAside!(show);

  void _leave(OpenPage? next) {
    if (!(closeOpen?.call() ?? false)) open.value = next;
  }

  final repositoryLists = RepositoryCache();

  final currentPage = ValueNotifier<PageViews?>(null);

  final reveal = ValueNotifier<Reveal?>(null);

  final pendingPlacementsDropped = ValueNotifier<int>(0);

  void dropPendingPlacements() {
    currentPage.value?.clearPending();
    pendingPlacementsDropped.value++;
  }

  final recent = ValueNotifier<List<String>>(const []);

  static const _recentKept = 8;

  Future<void> _loadRecent() async {
    try {
      final kept = await workspace.remembered(key: 'recent');
      if (kept != null && kept.isNotEmpty) recent.value = kept.split(',');
    } on Object {
      recent.value = const [];
    }
    open.addListener(_opened);
  }

  void _opened() {
    final page = open.value?.page;
    if (open.value?.table != null ||
        page == null ||
        page.isEmpty ||
        unsaved.holds(page)) {
      return;
    }
    visited(page);
  }

  void visited(String page) {
    if (recent.value.firstOrNull == page) return;
    recent.value = [
      page,
      for (final kept in recent.value)
        if (kept != page) kept,
    ].take(_recentKept).toList();
    unawaited(
      workspace
          .remember(key: 'recent', value: recent.value.join(','))
          .then((_) {}, onError: (Object _) {}),
    );
  }

  NoticeSink? _sink;
  final _queued = <(NoticeLevel, String)>[];

  NoticeSink? get notify => _sink;

  set notify(NoticeSink? sink) {
    _sink = sink;
    if (sink == null) return;
    for (final (level, text) in _queued) {
      sink(level, text);
    }
    _queued.clear();
  }

  void Function(String draft)? askLiquid;

  Future<void> Function(String request)? askTide;

  final problem = ValueNotifier<String?>(null);

  final _trees = <String, ValueNotifier<List<BridgePage>>>{};
  final _treeReads = <String, _Reread>{};
  final _treeStale = <String>{};
  var _stamp = 0;
  final _touched = <String, int>{};
  final _writing = <String, int>{};
  final _renamedPages = <String, Set<String>>{};
  final _staleTitles = <String, String>{};
  final _followed = <StreamSubscription<BridgeChange>>[];
  Future<void> _applied = Future.value();
  bool _disposed = false;
  bool get closed => _disposed;

  ValueListenable<List<BridgePage>> pages(String area) =>
      _trees.putIfAbsent(area, () => ValueNotifier(const []));

  final _sources = <String, ValueNotifier<List<BridgeSource>>>{};

  ValueListenable<List<BridgeSource>> sources(String area) =>
      _sources.putIfAbsent(area, () => ValueNotifier(const []));

  Stream<void> watchSource(String source) async* {
    final path = await workspace.sourcePath(sourceId: source);
    if (path != null) yield* SourcePlatform.watch(path);
  }

  void _added(OpenPage added, String told, bool Function()? here) {
    if (here?.call() ?? unsaved.shownIn(added.area)) {
      open.value = added;
    } else {
      _notify(NoticeLevel.info, told, open: () => open.value = added);
    }
  }

  Future<void> pickSource(
    String area, {
    String? parent,
    bool Function()? here,
  }) async {
    final path = (await SourcePlatform.pick()).firstOrNull;
    if (path == null) return;
    await addSource(area, parent: parent, path: path, here: here);
  }

  Future<void> addSource(
    String area, {
    String? parent,
    required String path,
    bool Function()? here,
  }) async {
    try {
      final source = await track(
        edited(workspace.addSource(area: area, parent: parent, path: path)),
      );
      _added(
        OpenPage.source(area, source),
        'Added “${path.split(Platform.pathSeparator).last}”.',
        here,
      );
    } on Object catch (error) {
      report('Liquid did not add this Source: $error');
    }
  }

  Future<void> addRepositories(
    String area, {
    String? parent,
    required List<BridgeSourceRepository> repositories,
    required List<String> hosts,
    bool Function()? here,
  }) async {
    try {
      final added = await track(
        workspace.addRepositories(
          area: area,
          parent: parent,
          repositories: repositories,
        ),
      );
      for (final (at, source) in added.indexed) {
        await workspace.setReadThrough(sourceId: source, host: hosts[at]);
      }
      final names = [
        for (final repository in repositories)
          '${repository.owner}/${repository.name}',
      ];
      _added(
        OpenPage.ofSource(area, added.first, BridgeSourceKind.repository),
        names.length == 1
            ? 'Added “${names.single}”.'
            : 'Added ${names.length} repositories.',
        here,
      );
    } on Object catch (error) {
      report('Liquid did not add these repositories: $error');
    }
  }

  String? areaOfPage(String page) {
    for (final area in areas.value) {
      if (pages(area.id).value.any((known) => known.id == page)) return area.id;
    }
    return null;
  }

  bool openPageById(String page) {
    final area = areaOfPage(page);
    if (area != null) open.value = OpenPage(area, page);
    return area != null;
  }

  String? areaOfSource(String source) {
    for (final area in areas.value) {
      if (sources(area.id).value.any((known) => known.id == source)) {
        return area.id;
      }
    }
    return null;
  }

  bool openSourceTab(String source, BridgeSourceList list, String tab) {
    final area = areaOfSource(source);
    if (area != null) {
      open.value = OpenPage.repository(area, source, list, tab: tab);
    }
    return area != null;
  }

  Future<void> pickMarkdown(
    String area, {
    String? parent,
    bool Function()? here,
  }) async {
    final paths = await SourcePlatform.pick(multiple: true);
    if (paths.isNotEmpty) {
      await importMarkdown(area, parent: parent, paths: paths, here: here);
    }
  }

  Future<void> importMarkdown(
    String area, {
    String? parent,
    required List<String> paths,
    bool Function()? here,
  }) async {
    try {
      final page = await track(
        edited(
          workspace.importMarkdown(area: area, parent: parent, paths: paths),
        ),
      );
      final name = paths.length == 1
          ? '“${paths.single.split(Platform.pathSeparator).last}”'
          : '${paths.length} items';
      _added(OpenPage(area, page), 'Imported $name.', here);
    } on Object catch (error) {
      report('Liquid did not import this Markdown: $error');
    }
  }

  final _located = StreamController<String>.broadcast();

  Stream<String> get located => _located.stream;

  Future<void> locateSource(String source, {required bool folder}) async {
    final path = folder
        ? await SourcePlatform.pickFolder()
        : (await SourcePlatform.pick()).firstOrNull;
    if (path == null) return;
    try {
      await workspace.locateSource(sourceId: source, path: path);
      if (!_disposed) _located.add(source);
    } on Object catch (error) {
      report('Liquid did not use this file: $error');
    }
  }

  Future<void> removeSource(String source) async {
    if (open.value?.source == source) _leave(null);
    repositoryLists.drop(source);
    try {
      await workspace.removeSource(sourceId: source);
    } on Object catch (error) {
      report('Liquid did not remove this Source: $error');
    }
  }

  Future<void> setReadThrough(String source, String host) async {
    try {
      await workspace.setReadThrough(sourceId: source, host: host);
    } on Object catch (error) {
      report('Liquid did not change where this Source reads through: $error');
      return;
    }
    repositoryLists.drop(source);
    reread(source);
  }

  final _rereads = StreamController<String>.broadcast();

  Stream<String> get rereads => _rereads.stream;

  void reread(String source) {
    if (!_disposed) _rereads.add(source);
  }

  Future<bool> changeRepository(
    String source,
    BridgeSourceRepository repository,
  ) async {
    try {
      await workspace.changeRepository(
        sourceId: source,
        repositoryTo: repository,
      );
    } on Object catch (error) {
      report('Liquid did not change this Source’s repository: $error');
      return false;
    }
    repositoryLists.drop(source);
    return true;
  }

  Future<void> moveSource(
    String source, {
    String? parent,
    String? after,
  }) async {
    try {
      await track(
        workspace.moveSource(sourceId: source, parent: parent, after: after),
      );
    } on Object catch (error) {
      report('Liquid did not move this Source: $error');
    }
  }

  List<BridgePage> visiblePages(String area) {
    final hidden = <String?>{};
    final shown = <BridgePage>[];
    for (final page in pages(area).value) {
      page.template || (page.parent != null && hidden.contains(page.parent))
          ? hidden.add(page.id)
          : shown.add(page);
    }
    return shown;
  }

  String? get shownArea {
    final shown = open.value?.area;
    return areas.value.any((area) => area.id == shown)
        ? shown
        : areas.value.firstOrNull?.id;
  }

  String areaName(String area) =>
      areas.value.where((known) => known.id == area).firstOrNull?.name ?? '';

  Set<String> branchOf(String area, String page) {
    final tree = pages(area).value;
    final at = tree.indexWhere((known) => known.id == page);
    final branch = {if (at >= 0) page};
    for (final known in tree.skip(at + 1)) {
      if (branch.contains(known.parent)) branch.add(known.id);
    }
    return branch;
  }

  Future<void> deletePage(String area, String page) async {
    final tree = pages(area).value;
    final at = tree.indexWhere((known) => known.id == page);
    if (at < 0) return;
    final visible = visiblePages(area);
    final above = visible.indexWhere((known) => known.id == page);
    final branch = branchOf(area, page);
    final next = above > 0
        ? visible[above - 1]
        : visible.where((known) => !branch.contains(known.id)).firstOrNull;
    final opened = open.value;
    if (opened != null && opened.area == area && branch.contains(opened.page)) {
      _leave(next == null ? null : OpenPage(area, next.id));
    }
    final BridgePage(:title, :template) = tree[at];
    final what = template ? 'template' : 'Page';
    try {
      await apply(mutation(BridgeMutationKind.deletePage, page: page));
    } on Object catch (error) {
      report('Liquid did not delete this $what: $error');
      return;
    }
    _notify(
      NoticeLevel.info,
      'Deleted the $what “${title.isEmpty ? 'Untitled' : title}”',
      undo: () => unawaited(undo()),
    );
  }

  Future<void> movePage(String page, {String? parent, String? after}) async {
    try {
      await track(
        apply(
          mutation(
            BridgeMutationKind.movePage,
            page: page,
            parent: parent,
            after: after,
          ),
        ),
      );
    } on Object catch (error) {
      report('Liquid did not move this Page: $error');
    }
  }

  void _notify(
    NoticeLevel level,
    String text, {
    VoidCallback? undo,
    VoidCallback? open,
  }) {
    if (_disposed) return;
    final sink = _sink;
    if (sink == null) {
      _queued.add((level, text));
      return;
    }
    sink(level, text, undo: undo, open: open);
  }

  void report(String problem) => _notify(NoticeLevel.error, problem);

  void readFailed(Object error) => _show(
    'Liquid could not read the Workspace, so what shows may be out of date: $error',
  );

  void readSucceeded() => _show(null);

  Future<BridgeAnswer> read(BridgeQuery asked) async {
    final answer = await workspace.query(query: asked);
    readSucceeded();
    return answer;
  }

  final setups = <String, SetupQueue>{};

  Future<List<(String, BridgeView)>> viewsOfPages() async {
    final found = <(String, BridgeView)>[];
    for (final area in areas.value) {
      for (final page in pages(area.id).value.take(50)) {
        final views = (await read(query(BridgeQueryKind.views, page: page.id)))
            .views;
        found.addAll([for (final view in views) (page.id, view)]);
      }
    }
    return found;
  }

  void _show(String? read) {
    if (_disposed) return;
    problem.value = read;
  }

  Future<void> get settled =>
      Future.wait([_applied, for (final queue in setups.values) queue.done]);

  Future<BridgeApplied> apply(
    BridgeMutation change, {
    EditChain? chain,
    bool Function(Object error)? shouldReport,
  }) {
    var stored = true;
    if (change.page case final page? when unsaved.holds(page)) {
      unawaited(
        unsaved.store(page).then((_) {}, onError: (_) => stored = false),
      );
    }
    final shown = _applied
        .then((_) => _applyIn(chain, change))
        .then(
          (applied) {
            _show(null);
            ran(applied.ran);
            return applied;
          },
          onError: (Object error) {
            if (stored && (shouldReport?.call(error) ?? true)) {
              report('Liquid did not save this change: $error');
            }
            throw error;
          },
        );
    _applied = shown.then<void>((_) {}, onError: (_) {});
    return shown;
  }

  Future<BridgeApplied> _applyIn(
    EditChain? chain,
    BridgeMutation change,
  ) async {
    if (chain?.refused case final refused?) throw refused;
    try {
      final applying = workspace.apply(mutation: change);
      return await (change.kind == BridgeMutationKind.followConversationTitle
          ? applying
          : edited(applying));
    } on Object catch (error) {
      chain?.refused = error;
      rethrow;
    }
  }

  Future<OpenPage?> start({bool show = true}) async {
    await _loadLayout();
    await _loadRecent();
    await keptTabs.load();
    await agentWork.start();
    final areas = _Reread(_readAreas);
    _listen(const BridgeResource(kind: BridgeResourceKind.areas), areas);
    final tables = _Reread(_readTables);
    _listen(const BridgeResource(kind: BridgeResourceKind.tables), tables);
    _listen(
      const BridgeResource(kind: BridgeResourceKind.apps),
      _Reread(readApps),
    );
    final automations = _Reread(_readAutomations);
    _listen(
      const BridgeResource(kind: BridgeResourceKind.automations),
      automations,
    );
    _listen(
      const BridgeResource(kind: BridgeResourceKind.starts),
      _Reread(_readStarts),
    );
    _listen(
      const BridgeResource(kind: BridgeResourceKind.roles),
      _Reread(_readRoles),
    );
    _listen(
      const BridgeResource(kind: BridgeResourceKind.workspace),
      _Reread(_readNamed),
    );
    _listen(
      const BridgeResource(kind: BridgeResourceKind.reviews),
      _Reread(_readReviews),
    );
    _listen(
      const BridgeResource(kind: BridgeResourceKind.templates),
      _Reread(templates.read),
    );
    final first = await workspace.query(query: query(BridgeQueryKind.areas));
    if (first.count == 0) {
      final private = await apply(
        mutation(BridgeMutationKind.createArea, text: 'Private'),
      );
      final id = newId();
      await apply(
        mutation(
          BridgeMutationKind.createPage,
          area: private.area!,
          text: '',
          id: id,
        ),
      );
      return show ? OpenPage(private.area!, id, fresh: true) : null;
    }
    if (!show || keptTabs.tabs.isNotEmpty) return null;
    final area = first.areas.first.id;
    final pages = await workspace.query(
      query: query(BridgeQueryKind.pages, area: area),
    );
    return switch (pages.pages.firstOrNull) {
      final page? => OpenPage(area, page.id),
      null => null,
    };
  }

  void newPage(String area, {String? parent}) =>
      unsaved.start(area, parent: parent);

  Future<void> addTable(String page) async => unsaved.holds(page)
      ? await unsaved.store(page, table: newId())
      : await apply(
          mutation(BridgeMutationKind.addDatabaseBlock, page: page, text: ''),
        );

  Future<BridgeApplied> created(
    String id,
    BridgeMutation change, {
    bool Function(Object error)? shouldReport,
  }) {
    final made = apply(change, shouldReport: shouldReport);
    trackPage(id, made.then<void>((_) {}));
    return made;
  }

  Future<bool> makePage(
    String area,
    BridgeMutation Function(String id) change, {
    required String refused,
  }) async {
    final id = newId();
    final made = created(id, change(id), shouldReport: unreported);
    openNew(() => open.value = OpenPage(area, id));
    try {
      await made;
      return true;
    } on Object catch (error) {
      report('$refused: $error');
      return false;
    }
  }

  Future<void> duplicatePage(String page) async {
    final area = areaOfPage(page);
    if (area == null) return;
    await makePage(
      area,
      (id) => mutation(
        BridgeMutationKind.duplicatePage,
        page: page,
        on: templates.holding(area, page) == page,
        id: id,
      ),
      refused: 'Liquid did not duplicate this Page',
    );
  }

  Future<void> newTable(String area) async {
    final id = newId();
    final made = created(
      id,
      mutation(BridgeMutationKind.createTable, area: area, text: '', id: id),
    );
    openNew(() => openTable(id));
    await made;
  }

  OpenPage? _back;

  int _rowReveals = 0;

  void openTable(String table, {String? row}) {
    if (open.value case final page? when page.table == null) _back = page;
    open.value = OpenPage.table(
      table,
      row: row,
      rowReveal: row == null ? null : ++_rowReveals,
    );
  }

  Future<void> deleteTable(String table) async {
    if (open.value?.table == table) _leave(_back);
    await apply(mutation(BridgeMutationKind.deleteTable, block: table));
  }

  Future<void> _readNamed() async {
    final answer = await read(query(BridgeQueryKind.workspace));
    if (!_disposed) {
      named.value = (name: answer.text ?? '', icon: answer.icon ?? '');
    }
  }

  Future<void> renameWorkspace(String name) =>
      apply(mutation(BridgeMutationKind.renameWorkspace, text: name));

  Future<String> createArea(String name, {String? id}) async =>
      (await apply(mutation(BridgeMutationKind.createArea, text: name, id: id)))
          .area!;

  Future<void> renameArea(String area, String name) =>
      apply(mutation(BridgeMutationKind.renameArea, area: area, text: name));

  Future<void> setWorkspaceIcon(String icon) =>
      apply(mutation(BridgeMutationKind.setWorkspaceIcon, text: icon));

  Future<void> _readTables() async {
    final read = <BridgeTable>[];
    var count = 0;
    do {
      final answer = await this.read(
        query(BridgeQueryKind.tables, start: read.length),
      );
      count = answer.count;
      if (answer.tables.isEmpty) break;
      read.addAll(answer.tables);
    } while (read.length < count);
    if (_disposed) return;
    tablesRead = true;
    tables.value = read;
  }

  Future<void> _readRoles() async {
    final answer = await read(query(BridgeQueryKind.roles));
    final agents = await read(query(BridgeQueryKind.agentRoles));
    if (!_disposed) {
      roles.value = answer.roles;
      agentRoles.value = agents.agentRoles;
    }
  }

  Future<void> readApps() async {
    final answer = await read(query(BridgeQueryKind.apps));
    if (_disposed) return;
    appsRead = true;
    apps.value = answer.apps;
    await agentWork.watchApps(answer.apps);
  }

  Future<BridgeApp> appSummary(BridgeAppEntry app, {bool fresh = false}) {
    if (fresh) _summaries.remove(app.id);
    return _summaries.putIfAbsent(app.id, () async {
      try {
        final answer = await read(
          query(BridgeQueryKind.app, page: app.page, block: app.id),
        );
        return answer.app!;
      } on Object {
        _summaries.remove(app.id);
        rethrow;
      }
    });
  }

  Future<void> _readAutomations() async {
    final answer = await read(query(BridgeQueryKind.automations));
    if (!_disposed) automations.value = answer.automations;
  }

  Future<void> rename(String page, String title) {
    if (unsaved.holds(page)) {
      return title.isEmpty ? Future.value() : unsaved.store(page, title: title);
    }
    _writing[page] = (_writing[page] ?? 0) + 1;
    _touched[page] = ++_stamp;
    if (areaOfPage(page) case final area?) _retitle(area, page, title);
    return apply(
      mutation(BridgeMutationKind.renamePage, page: page, text: title),
    ).whenComplete(() => _settled(page));
  }

  void _settled(String page) {
    final writes = _writing[page]! - 1;
    if (writes > 0) {
      _writing[page] = writes;
    } else {
      _writing.remove(page);
    }
    _touched[page] = ++_stamp;
    if (!_writing.containsKey(page)) _rereadStale(page);
  }

  void _retitle(String area, String page, String title) {
    _trees[area]!.value = [
      for (final known in _trees[area]!.value)
        if (known.id == page) _titled(known, title) else known,
    ];
  }

  BridgePage _titled(BridgePage page, String title) => BridgePage(
    id: page.id,
    parent: page.parent,
    title: title,
    icon: page.icon,
    template: page.template,
    protected: page.protected,
  );

  Future<void> setPageIcon(String page, String icon) =>
      apply(mutation(BridgeMutationKind.setPageIcon, page: page, text: icon));

  Future<void> setTableIcon(String table, String icon) => apply(
    mutation(BridgeMutationKind.setTableIcon, block: table, text: icon),
  );

  String titleOf(String page) {
    for (final tree in _trees.values) {
      for (final known in tree.value) {
        if (known.id == page) return known.title;
      }
    }
    return '';
  }

  void inform(String text, {VoidCallback? undo}) =>
      _notify(NoticeLevel.info, text, undo: undo);

  String iconOf(String page) {
    for (final tree in _trees.values) {
      for (final known in tree.value) {
        if (known.id == page) return known.icon;
      }
    }
    return '';
  }

  Future<void> readPages(String area) {
    _treeStale.add(area);
    return _treeReads[area]?.call() ?? Future.value();
  }

  void followArea(String area) {
    if (_treeReads.containsKey(area) || _disposed) return;
    pages(area);
    _listenPages(area);
  }

  void _listen(BridgeResource resource, _Reread reread) {
    _followed.add(
      follow(
        workspace,
        resource,
      ).listen((_) => unawaited(_guarded(reread)), onError: readFailed),
    );
  }

  Future<void> _guarded(_Reread reread) async {
    try {
      await reread();
    } on Object catch (error) {
      readFailed(error);
    }
  }

  Future<void> _readAreas() async {
    final read = <BridgeArea>[];
    var count = 0;
    do {
      final answer = await this.read(
        query(BridgeQueryKind.areas, start: read.length),
      );
      count = answer.count;
      if (answer.areas.isEmpty) break;
      read.addAll(answer.areas);
    } while (read.length < count);
    if (_disposed) return;
    for (final area in read) {
      if (_treeReads.containsKey(area.id)) continue;
      pages(area.id);
      _listenPages(area.id);
    }
    areas.value = read;
  }

  void _listenPages(String area) {
    final reread = _treeReads[area] = _Reread(() => _readPages(area));
    _followed.add(
      follow(
        workspace,
        BridgeResource(kind: BridgeResourceKind.pages, area: area),
      ).listen((change) {
        if (change.resource.page case final page?) {
          _renamedPages.putIfAbsent(area, () => {}).add(page);
        } else {
          _treeStale.add(area);
        }
        unawaited(_guarded(reread));
      }, onError: readFailed),
    );
  }

  bool _holdsTitle(String page, int since) =>
      _writing.containsKey(page) || (_touched[page] ?? 0) > since;

  BridgePage _heldTitle(String area, BridgePage read, int since) {
    if (!_holdsTitle(read.id, since)) return read;
    for (final known in _trees[area]!.value) {
      if (known.id == read.id) {
        if (known.title != read.title) {
          _staleTitles[read.id] = area;
          if (!_writing.containsKey(read.id)) _rereadStale(read.id);
        }
        return _titled(read, known.title);
      }
    }
    return read;
  }

  void _rereadStale(String page) {
    if (_staleTitles.remove(page) case final area?) {
      _renamedPages.putIfAbsent(area, () => {}).add(page);
      unawaited(_guarded(_treeReads[area]!));
    }
  }

  Future<void> _readPages(String area) async {
    final since = _stamp;
    if (!_treeStale.remove(area)) {
      for (final page in _renamedPages.remove(area) ?? const <String>{}) {
        final answer = await this.read(
          query(BridgeQueryKind.pages, area: area, page: page),
        );
        if (_disposed) return;
        if (answer.pages.firstOrNull case final stored?) {
          final held = _heldTitle(area, stored, since);
          _trees[area]!.value = [
            for (final known in _trees[area]!.value)
              if (known.id == page) held else known,
          ];
        }
      }
      return;
    }
    _renamedPages.remove(area);
    final read = <BridgePage>[];
    var count = 0;
    do {
      final answer = await this.read(
        query(BridgeQueryKind.pages, area: area, start: read.length),
      );
      count = answer.count;
      if (answer.pages.isEmpty) break;
      read.addAll(answer.pages);
    } while (read.length < count);
    final sources = await workspace.sources(area: area);
    if (_disposed) return;
    _trees[area]!.value = [
      for (final page in read) _heldTitle(area, page, since),
    ];
    (this.sources(area) as ValueNotifier<List<BridgeSource>>).value = sources;
  }

  final finishing = <VoidCallback>{};

  bool get quitting => _quitting;
  bool _quitting = false;

  final _tracked = <Future<void>>{};

  final _pages = <String, Future<void>>{};

  Future<void>? pageWork(String page) => _pages[page];

  void trackPage(String page, Future<void> work) {
    _pages[page] = work;
    track(work);
    unawaited(
      work.then<void>((_) {}, onError: (Object _) {}).whenComplete(() {
        if (identical(_pages[page], work)) _pages.remove(page);
      }),
    );
  }

  Future<T> track<T>(Future<T> work) {
    final settled = work.then<void>((_) {}, onError: (Object _) {});
    _tracked.add(settled);
    unawaited(settled.whenComplete(() => _tracked.remove(settled)));
    return work;
  }

  Future<void> drain() async {
    _quitting = true;
    for (final finish in [...finishing]) {
      finish();
    }
    Future<void> last;
    do {
      await Future.wait([..._tracked]);
      last = _applied;
      await last;
    } while (!identical(last, _applied) || _tracked.isNotEmpty);
  }

  Future<void> dispose() async {
    _disposed = true;
    final followed = [..._followed];
    _followed.clear();
    await Future.wait(followed.map((subscription) => subscription.cancel()));
    areas.dispose();
    repositoryLists.dispose();
    pendingPlacementsDropped.dispose();
    tables.dispose();
    templates.dispose();
    automations.dispose();
    starts.dispose();
    roles.dispose();
    agentRoles.dispose();
    apps.dispose();
    pageHistory.dispose();
    history.dispose();
    edits.dispose();
    reviews.dispose();
    named.dispose();
    folded.dispose();
    open.dispose();
    problem.dispose();
    for (final tree in _trees.values) {
      tree.dispose();
    }
    for (final sources in _sources.values) {
      sources.dispose();
    }
    agentWork.dispose();
    await _located.close();
    await _rereads.close();
  }
}
