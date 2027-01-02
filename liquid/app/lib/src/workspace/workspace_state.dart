import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:file_selector/file_selector.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';

import '../comment_draft.dart';
import '../format.dart' show counted;
import '../random_hex.dart';
import '../rust/api/automation.dart';
import '../rust/api/chart.dart';
import '../rust/api/database.dart';
import '../rust/api/replica.dart';
import '../rust/api/role.dart';
import '../rust/api/section.dart';
import '../rust/api/source.dart';
import '../settings_file.dart';
import '../rust/api/drawing.dart';
import '../rust/api/history.dart';
import '../rust/api/moving.dart';
import '../rust/api/workspace.dart';
import '../rust/third_party/liquid_core.dart';
import '../session/session_state.dart';
import '../theme/seam_lights.dart';
import '../under_key.dart';
import 'web/web_embeds.dart';
import 'agent_work.dart';
import '../finishing.dart';
import 'cell_values.dart' show emptyValue;
import 'table_data.dart' show cellOf;
import 'follow.dart';
import 'kept_read.dart';
import 'kept_tabs.dart';
import 'favorites.dart';
import 'local_model.dart';
import 'lookup.dart';
import 'page_views.dart';
import 'paste.dart' show PageCopy;
import 'page_writing.dart';
import 'pending_setup.dart';
import 'pending_values.dart';
import 'repository_rows.dart';
import 'reread.dart';
import 'row_agents.dart';
import 'row_pages.dart';
import 'source_files.dart';
import 'undo_notice.dart';
import 'unsaved_pages.dart';
import 'workspace_templates.dart';
import 'new_day.dart';

class _ReadProblem()
    extends ChangeNotifier
    implements ValueListenable<String?> {
  Object? _owner;
  @override
  String? value;

  void show(Map<Object?, String> failures) {
    final owner = failures.keys.lastOrNull;
    final message = failures.values.lastOrNull;
    if (owner == _owner && message == value) return;
    _owner = owner;
    value = message;
    notifyListeners();
  }
}

const window = 500;

const _seenChanges = 'seen changes';

typedef PageMatch = ({String line, TextRange word});
typedef Reveal = ({String page, String block, int? offset, PageMatch? find});

typedef NoticeSink = void Function(
  NoticeLevel level,
  String text, {
  VoidCallback? undo,
  VoidCallback? open,
  String? openLabel,
  Future<void>? until,
});

class SubmittedFormula(var int end, final String text) {
  BridgeMark? value;
  int get start => end - text.length;
}

class _Reverted(final String text) {
  Completer<void>? told;
  String? again;
}

typedef HistoryShown = ({String? block, String name, String? page});

String newId() => randomHex(16);

extension RefusedRevert on BridgeReverted {
  bool get refused => conflict || moved != null;
}

String conflictOf(BridgeReverted reverted) => switch (reverted.laterTitle) {
  final title? => 'It cannot be reverted cleanly: “$title” changed it later.',
  null =>
    'It cannot be reverted cleanly: a later change touched the same thing.',
};

BridgeMutation mutation(
  BridgeMutationKind kind, {
  List<String>? named,
  List<String> views = const [],
  BlockTurn? turn,
  String? area,
  String? page,
  String? parent,
  String? block,
  String? view,
  String? id,
  String? after,
  String? replace,
  bool last = false,
  String? text,
  int at = 0,
  int delete = 0,
  List<BridgeSectionEdit> edits = const [],
  String? field,
  String? row,
  String? option,
  BridgeNumberFormat? format,
  AddressKind? address,
  FieldKind? fieldKind,
  String? link,
  int color = 0,
  BridgeCell? cell,
  BridgeCell? from,
  String? tab,
  Tile? tile,
  String? lastView,
  BridgeLayout layout = .table,
  List<BridgeTab> tabs = const [],
  String? mediaType,
  String? attachment,
  DrawingStyle? drawingStyle,
  BridgeDrawingEdit? drawing,
  String? line,
  LineSetup? lineSetup,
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
  String? source,
  String? table,
  String? prefix,
  ConversationThread? conversation,
  Embed? embed,
  int? height,
  List<String> tables = const [],
  String? column,
  String? value,
  List<String> values = const [],
  String? afterTable,
  List<BridgeFieldCell> cells = const [],
  String? comment,
  List<String> rows = const [],
  List<BridgeFieldMove> moves = const [],
  BridgeRegroup? sub,
}) => BridgeMutation(
  kind: kind,
  named: named,
  views: views,
  turn: turn,
  area: area,
  page: page,
  parent: parent,
  block: block,
  view: view,
  id: id,
  after: after,
  replace: replace,
  last: last,
  text: text,
  at: at,
  delete: delete,
  edits: edits,
  field: field,
  row: row,
  option: option,
  format: format,
  address: address,
  fieldKind: fieldKind,
  link: link,
  color: color,
  cell: cell,
  from: from,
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
  source: source,
  table: table,
  prefix: prefix,
  conversation: conversation,
  embed: embed,
  height: height,
  tables: tables,
  column: column,
  value: value,
  values: values,
  afterTable: afterTable,
  cells: cells,
  comment: comment,
  rows: rows,
  moves: moves,
  sub: sub,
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
  List<BridgeFilter> within = const [],
  String? row,
  String? search,
  List<BridgeFieldTotal> totals = const [],
  BridgeGroupUnit? groupUnit,
  String? view,
  List<String> tables = const [],
  String? step,
  BridgeSubGrouping? sub,
  bool? emptyGroups,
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
  row: row,
  search: search,
  totals: totals,
  view: view,
  tables: tables,
  step: step,
  sub: sub,
  emptyGroups: emptyGroups,
);

typedef CopiedView = ({
  PageCopy copy,
  String table,
  String title,
  List<BridgeTab> tabs,
});

typedef BlockSource = ({String view, int version, String name});
typedef CopiedBlock = ({PageCopy copy, String page, List<BlockSource> blocks});

bool unreported(Object _) => false;

typedef _DraftFailure = ({
  String error,
  List<Object> revisions,
  PageDrafts store,
});

const leaveUnsavedLabel = 'Leave without saving';

class _Wanted(
  final bool Function(BridgeRowPage place, RowOf? asked) is_, {
  final bool aside = false,
  final bool write = false,
});

@immutable
class const OpenPage._({
  final String area = '',
  final String page = '',
  final bool fresh = false,
  final bool review = false,
  final String? table,
  final String? row,
  final String? rowOf,
  final int? rowReveal,
  final BridgeFilter? filter,
  final String? source,
  final String inside = '',
  final BridgeSourceList? list,
  final RepositoryRow? peek,
  final String? tab,
  final String? app,
  final String title = '',
}) {
  const OpenPage(String area, String page, {bool fresh = false})
    : this._(area: area, page: page, fresh: fresh);

  const OpenPage.rowPage(
    String area,
    String page, {
    required String table,
    required String row,
    bool fresh = false,
  }) : this._(area: area, page: page, rowOf: table, row: row, fresh: fresh);

  const OpenPage.table(
    String table, {
    String? row,
    int? rowReveal,
    BridgeFilter? filter,
  }) : this._(table: table, row: row, rowReveal: rowReveal, filter: filter);

  const OpenPage.source(String area, String source, {String inside = ''})
    : this._(area: area, source: source, inside: inside);

  const OpenPage.repository(
    String area,
    String source,
    BridgeSourceList list, {
    RepositoryRow? peek,
    String? tab,
  }) : this._(area: area, source: source, list: list, peek: peek, tab: tab);

  const OpenPage.app(
    String page,
    String? app,
    String title, {
    bool review = false,
  }) : this._(page: page, app: app, title: title, review: review);

  factory OpenPage.ofSource(
    String area,
    String source,
    BridgeSourceKind kind,
  ) => kind == .repository
      ? .repository(area, source, .pullRequests)
      : .source(area, source);

  bool get reveals =>
      filter != null || rowReveal != null || peek != null || tab != null;
}

abstract final class SourcePlatform() {
  static bool get separateFolders => !Platform.isMacOS;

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

  static Stream<String> Function(String folder) watchFolder = (folder) {
    final watched = Directory(folder);
    if (!watched.existsSync()) return const Stream.empty();
    return watched.watch().expand(
      (event) => [
        event.path,
        if (event case FileSystemMoveEvent(:final destination?)) destination,
      ],
    );
  };
}

typedef WriteInTurn = Future<T> Function<T>(
  Future<T> Function(LiquidWorkspace workspace) change,
  BridgeApplied? Function(T done) applied,
);

class WorkspaceState(
  final LiquidWorkspace workspace, {
  final SettingsFile? layout,
  final int weekBegins = 0,
}) {
  CopiedView? copiedView;

  CopiedBlock? copiedBlock;

  String get builtInAgent => workspace.builtInAgent();

  final folded = ValueNotifier<Set<String>>(const {});
  final unfolded = <String, Set<String>>{};

  bool _layoutLoaded = false;

  void restoreUnfolded(Map<String, Set<String>>? previous) {
    if (!_layoutLoaded && previous != null) unfolded.addAll(previous);
  }

  Future<void> _loadLayout() async {
    final json = await layout?.load();
    _layoutLoaded = json != null;
    if (json?['unfolded'] case final Map<String, Object?> areas) {
      for (final area in areas.entries) {
        if (area.value case final List<Object?> branches) {
          unfolded[area.key] = branches.whereType<String>().toSet();
        }
      }
    }
    if (json?['folded'] case final List<Object?> folded) {
      this.folded.value = {...folded.whereType<String>()};
    }
  }

  void toggleFold(String section) {
    final folded = {...this.folded.value};
    if (!folded.remove(section)) folded.add(section);
    this.folded.value = folded;
    saveLayout();
  }

  void saveLayout() {
    final layout = this.layout;
    if (layout == null) return;
    final json = {
      'folded': folded.value.toList(),
      'unfolded': {
        for (final area in unfolded.entries)
          if (area.value.isNotEmpty) area.key: area.value.toList(),
      },
    };
    _layoutSaving = track(
      _layoutSaving
          .then((_) => layout.save(json))
          .then<void>((_) {}, onError: (Object _) {}),
    );
  }

  Future<void> _layoutSaving = Future.value();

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

  late final localModel = LocalModelState(this);

  late final templates = WorkspaceTemplates(this);

  late final webEmbeds = WebEmbeds(this);

  void Function([String? automation])? showAutomation;

  void Function(BridgeMovedSince since)? movedSince;

  Future<void> _readAsks() async {
    await localModel.readAsks();
    if (starts.value.any((start) => start.gathers)) await readStarts();
  }

  Future<void> readStarts() async {
    final read = await workspace.starts();
    if (!_disposed) starts.value = read;
  }

  final roles = ValueNotifier<List<BridgeRole>>(const []);

  final agentRoles = ValueNotifier<List<BridgeAgentRole>>(const []);

  final apps = ValueNotifier<List<AppEntry>>(const []);
  bool appsRead = false;
  late final agentWork = AgentWork(this);
  final _summaries = <String, Future<BridgeApp>>{};

  late final rowPages = RowPages(this, found: _openWanted)
    ..addListener(_followMoved);

  final history = ValueNotifier<HistoryShown?>(null);

  void showHistory(String? page) =>
      history.value = (block: null, name: '', page: page);

  final reviews = ValueNotifier<List<BridgePending>>(const []);

  final _pageCounts = <String, int>{};
  final _tableCounts = <String, int>{};

  int reviewCount(String id, {required bool table}) =>
      (table ? _tableCounts : _pageCounts)[id] ?? 0;

  late final _pending = KeptRead(
    workspace.pendingReader(),
    (part) => part.pending,
  );

  Future<void> _readReviews() async {
    final read = await _pending();
    if (_disposed) return;
    _pageCounts.clear();
    _tableCounts.clear();
    for (final item in read) {
      for (final page in item.pages) {
        _pageCounts[page] = (_pageCounts[page] ?? 0) + 1;
      }
      for (final table in item.tables) {
        _tableCounts[table] = (_tableCounts[table] ?? 0) + 1;
      }
    }
    reviews.value = identical(read, reviews.value) ? [...read] : read;
  }

  Future<void> keep(List<String> actions) => track(_keep(actions));

  Future<void> _keep(List<String> actions) async {
    try {
      await turn(() => workspace.keep(actions: actions));
    } on Object catch (error) {
      report('Liquid did not keep this: $error');
    }
  }

  Future<BridgeReverted?> revertChanges(
    List<String> actions, {
    bool explain = true,
    bool undoes = false,
  }) => track(_revertChanges(actions, explain, undoes));

  Future<BridgeReverted?> _revertChanges(
    List<String> actions,
    bool explain,
    bool undoes,
  ) async {
    final BridgeReverted reverted;
    try {
      reverted = await inTurn(
        'Reverting…',
        (write) => write(
          (workspace) => workspace.revert(actions: actions),
          (_) => null,
        ),
        cancel: workspace.stopChange,
      );
    } on Object catch (error) {
      report('Liquid did not revert this: $error');
      await _tellReverts();
      return null;
    }
    if (reverted.purged) {
      report('Its content was deleted for good, so it cannot be reverted.');
    } else if (reverted.refused && explain) {
      reportConflict(reverted);
    } else if (!reverted.refused) {
      final BridgeReverted(:action, :left, :went, :stays) = reverted;
      if (action != null &&
          left != null &&
          (!undoes || went.isNotEmpty || undoNotice(left) != null)) {
        _reverts[action] = _Reverted(
          undoNotice(left, went: went, stays: stays)!,
        );
      }
      await _tellReverts(action);
      rowAgents?.reverted(actions);
    }
    return reverted;
  }

  final _reverts = <String, _Reverted>{};

  Future<void> _tellReverts([String? now]) async {
    if (_reverts.isEmpty && _undoButtons.isEmpty) return;
    final List<String> undone;
    try {
      undone = await workspace.undone(
        actions: [
          ...{..._reverts.keys, ..._undoButtons.values.expand((of) => of)},
        ],
      );
    } on Object catch (error) {
      return report('Liquid could not check what is still reverted: $error');
    }
    _undoButtons.removeWhere((button, actions) {
      final gone = actions.every(undone.contains);
      if (gone) withdrawUndo?.call(button);
      return gone;
    });
    for (final MapEntry(key: action, value: revert) in _reverts.entries) {
      final told = revert.told;
      if (undone.contains(action)) {
        told?.complete();
        revert.told = null;
      } else if (told == null) {
        if (action != now && _reverts.containsKey(now)) revert.again = now;
        if (revert.again case final again? when !undone.contains(again)) {
          continue;
        }
        final gone = revert.told = Completer();
        var undoing = false;
        _notify(
          .info,
          revert.text,
          undo: () {
            if (undoing) return;
            undoing = true;
            unawaited(
              revertChanges([
                action,
              ], undoes: true).whenComplete(() => undoing = false),
            );
          },
          until: gone.future,
        );
      }
    }
  }

  void tellLeft(BridgeLeft? left) {
    if (left == null) return;
    if (undoNotice(left) case final told?) _notify(.info, told);
  }

  void reportConflict(BridgeReverted reverted) {
    if ((reverted.moved, movedSince) case (final since?, final tell?)) {
      return tell(since);
    }
    report(
      [
        conflictOf(reverted),
        if (reverted.page != null) 'History can restore a version of the Page.',
      ].join(' '),
    );
  }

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

  final selectedCells = ValueNotifier<String?>(null);

  Completer<void>? _filterNotice;

  void hiddenByFilter(String table, String row) {
    _filterNotice?.complete();
    final until = _filterNotice = Completer<void>();
    _notify(
      .info,
      'A filter hides this row.',
      until: until.future,
      openLabel: 'Open row',
      open: () => unawaited(openRow(table, row)),
    );
  }

  void clearViewStatus() {
    showSelected(null);
    _filterNotice?.complete();
    _filterNotice = null;
  }

  void showSelected(String? cells) {
    if (!_disposed) selectedCells.value = cells;
  }

  Future<T> edited<T>(Future<T> change) async {
    final done = await change;
    if (!_disposed) edits.value++;
    return done;
  }

  Future<void>? input;
  final heldText = <PageDraft>{};

  Future<void> textStep(Future<void> Function() work) {
    final next =
        input?.then((_) => work(), onError: (Object _) => work()) ?? work();
    input = next;
    unawaited(
      next.then<void>((_) {}, onError: (Object _) {}).whenComplete(() {
        if (input == next) input = null;
      }),
    );
    return next;
  }

  void holdText(PageDraft draft, Object error) {
    heldText.add(draft);
    _notify(
      .error,
      'Liquid could not save your text: $error. Your edit is held here.',
      open: draft.retry,
      openLabel: 'Retry',
    );
  }

  void _retryText() {
    for (final draft in [...heldText]) {
      draft.retry();
    }
  }

  final submissions = <SubmittedFormula, PageDraft>{};

  Future<void> undo() async {
    if (submissions.remove(submissions.keys.lastOrNull) == null) {
      await track(_revise(workspace.undo, 'undo'));
    }
  }

  Future<void> redo() => track(_revise(() => edited(workspace.redo()), 'redo'));

  static const _quietly = Duration(milliseconds: 500);

  final working = ValueNotifier<Working?>(null);
  bool get revising => _revising != null;
  (Future<void>, Future<void>?, String)? _revising;
  var revised = 0;

  Future<void> _revise(
    Future<BridgeRevised?> Function() revise,
    String what,
  ) async {
    if (_revising == (_applied, input, what)) return;
    final doing = what == 'undo' ? 'Undoing…' : 'Redoing…';
    Future<void> run() =>
        inTurn(doing, (_) => _revised(revise), cancel: workspace.stopChange);
    _retryText();
    final done = input == null ? run() : textStep(run);
    final place = _revising = (_applied, input, what);
    try {
      await done;
    } on Object catch (error) {
      report('Liquid did not $what this: $error');
    } finally {
      if (_revising == place) _revising = null;
    }
  }

  Future<void> undoInTurn() => _revised(workspace.undo);

  Future<void> _revised(Future<BridgeRevised?> Function() revise) async {
    final from = open.value;
    try {
      final done = await revise();
      if (done == null) return;
      tellLeft(done.left);
      await _tellReverts();
      if (_disposed) return;
      await underKey(
        from,
        now: () => open.value,
        write: () => _openPlace(done.places, from),
      );
    } finally {
      revised++;
    }
  }

  Future<void> _openPlace(List<BridgePlace> places, OpenPage? from) async {
    bool inView(BridgePlace place) =>
        place.at.kind == .table && place.at.block == from?.table ||
        place.pages.contains(from?.page);
    if (places.any(inView)) return;
    for (final place in places) {
      if (place.at.kind == .automations) return showAutomation?.call();
      if (!await _reachable(place)) continue;
      if (_disposed) return;
      underKey(from, now: () => open.value, write: () => _openAt(place));
      return;
    }
  }

  Future<bool> _reachable(BridgePlace place) async {
    if (place.at.kind == .table) return true;
    final page = place.pages.firstOrNull;
    if (page == null) return false;
    if (place.area case final area? when areaOfPage(page) == null) {
      await readPages(area);
    }
    return areaOfPage(page) != null || await rowPages.find(page) != null;
  }

  void _openAt(BridgePlace place) {
    final BridgePlace(:at, :row, :pages) = place;
    if (at.kind == .table) return openTable(at.block!, row: row);
    unawaited(
      at.kind == .block
          ? openPassage(pages.first, at.block!, comment: false)
          : openPageById(pages.first),
    );
  }

  Future<T> _slowly<T>(
    String text,
    Future<T> Function() work, {
    String Function()? told,
    VoidCallback? cancel,
  }) async {
    void say(Working? now) {
      if (!_disposed) working.value = now;
    }

    void tell() => say((text: told?.call() ?? text, cancel: cancel));
    Timer? slow;
    slow = Timer(_quietly, () {
      tell();
      if (told != null) slow = Timer.periodic(_quietly, (_) => tell());
    });
    try {
      return await work();
    } finally {
      slow?.cancel();
      say(null);
    }
  }

  Future<Map<String, Allows>> allowsOn(String table) async {
    final answer = await read(query(.allows, block: table));
    return {for (final kept in answer.allows) kept.role: kept.allows};
  }

  String roleName(String role) =>
      roles.value.where((kept) => kept.id == role).firstOrNull?.setup.name ??
      'a deleted Role';

  static const _mostNotices = 3;

  void ran(List<BridgeRan> ran) {
    final by = <String, List<BridgeRan>>{};
    for (final run in ran) {
      if (run.automation.isEmpty && run.failure != null) {
        readFailed(run.failure!);
        continue;
      }
      (by[run.automation] ??= []).add(run);
    }
    for (final runs in by.values) {
      final name = runs.first.name;
      final failed = <String, int>{};
      for (final run in runs) {
        if (run.failure case final reason?) {
          failed[reason] = (failed[reason] ?? 0) + 1;
        }
      }
      for (final MapEntry(key: reason, value: rows) in failed.entries) {
        final often = rows == 1 ? '' : ' on ${counted(rows, 'row')}';
        _notify(.error, '“$name” did not run$often: $reason');
      }
      final notices = [
        for (final run in runs)
          if (run.failure == null) ...run.notices,
      ];
      for (final text in notices.take(_mostNotices)) {
        _notify(.info, text);
      }
      if (notices.length > _mostNotices) {
        _notify(
          .info,
          'And ${notices.length - _mostNotices} more from “$name”',
        );
      }
    }
  }

  Future<void> press(String table, String row, String field) =>
      track(_press(table, row, field));

  Future<void> _press(String table, String row, String field) async {
    if (!canPress(table, field)) return;
    try {
      ran(
        await direct(
          (workspace) => workspace.press(table: table, row: row, field: field),
          (_) => null,
        ),
      );
    } on Object catch (error) {
      report('Liquid did not run this button: $error');
    }
  }

  bool canPress(String table, String field) {
    final started = automations.value.where((automation) {
      final trigger = automation.setup.trigger;
      return trigger?.kind == .clicked &&
          trigger?.table == table &&
          trigger?.field == field;
    });
    if (started.any((automation) => automation.on_)) return true;
    if (started.firstOrNull case final off?) {
      showAutomation?.call(off.id);
    } else {
      _notify(
        .info,
        'This button has no Automation.',
        open: showAutomation,
        openLabel: 'Automations',
      );
    }
    return false;
  }

  Future<void> choosePairing(String automation) => track(() async {
    try {
      await turn(() => workspace.choosePairing(automation: automation));
    } on Object catch (error) {
      report('Liquid did not save this: $error');
    }
  }());

  Future<bool> testAutomation(String automation) =>
      track(_tested(() => workspace.test(automation: automation)));

  Future<bool> _tested(Future<BridgeRan> Function() test) async {
    try {
      final result = await turn(test);
      ran([result]);
      return result.action != null;
    } on Object catch (error) {
      report('Liquid did not test this Automation: $error');
      return false;
    }
  }

  Future<bool> testWithoutAgent(String automation) =>
      track(_tested(() => workspace.testWithoutAgent(automation: automation)));

  final open = ValueNotifier<OpenPage?>(null);

  late final unsaved = UnsavedPages(this);

  late final keptTabs = KeptTabs(workspace, rowPages);
  late final favorites = Favorites(this);

  late final seamLights = SeamLights(
    read: () => workspace.remembered(key: _seenChanges),
    write: (kept) => workspace.remember(key: _seenChanges, value: kept),
  );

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
  final commentReveal = ValueNotifier<({String page, String comment})?>(null);

  final pendingPlacementsDropped = ValueNotifier<int>(0);

  void dropPendingPlacements() {
    currentPage.value?.clearPending();
    _wanted = null;
    pendingPlacementsDropped.value++;
  }

  final recent = ValueNotifier<List<String>>(const []);

  static const _recentKept = 8;

  final _recentRows = <String, RowOf>{};

  Future<void> findRecentRows() async {
    for (final page in recent.value) {
      if (_recentRows[page] case (:final table, :final row)
          when rowPages[page] == null && !rowPages.gone(page)) {
        try {
          await rowPages.of(table, row, page: page);
        } on Object catch (error) {
          readFailed(error);
        }
      }
    }
  }

  Future<void> _loadRecent() async {
    await _loadKept('recent', (kept) {
      recent.value = [for (final entry in kept.split(',')) _recentPage(entry)];
    });
    await _loadKept(_filesKey, (kept) {
      recentFiles = [
        for (final entry in jsonDecode(kept) as List)
          if (entry case [final String source, final String path])
            BridgeListedFile(source: source, path: path),
      ];
    });
    open.addListener(_opened);
  }

  Future<void> _loadKept(String key, void Function(String kept) read) async {
    try {
      final kept = await workspace.remembered(key: key);
      if (kept != null && kept.isNotEmpty) read(kept);
    } on Object {
      return;
    }
  }

  void _remember(String key, String value) => unawaited(
    workspace
        .remember(key: key, value: value)
        .then((_) {}, onError: (Object _) {}),
  );

  static List<T> _latest<T>(T opened, List<T> before) => [
    opened,
    for (final kept in before)
      if (kept != opened) kept,
  ].take(_recentKept).toList();

  static const _filesKey = 'recent files';
  static const _filesBytes = 4096;

  var recentFiles = const <BridgeListedFile>[];

  void openedFile(String source, String path) => _keepFiles(
    _latest(BridgeListedFile(source: source, path: path), recentFiles),
  );

  void _keepFiles(List<BridgeListedFile> files) {
    String value() => jsonEncode([
      for (final file in files) [file.source, file.path],
    ]);
    while (utf8.encode(value()).length > _filesBytes) {
      files.removeLast();
    }
    if (listEquals(files, recentFiles)) return;
    recentFiles = files;
    _remember(_filesKey, value());
  }

  bool areaRead(String area) => _places.containsKey(area);

  void _forgetFiles() {
    final read = areas.value.every((area) => areaRead(area.id));
    if (!read) return;
    final here = {
      for (final area in areas.value)
        for (final source in sources(area.id).value) source.id,
    };
    final left = [
      for (final file in recentFiles)
        if (here.contains(file.source)) file,
    ];
    if (left.length < recentFiles.length) _keepFiles(left);
  }

  String _recentPage(String entry) {
    final [page, ...of] = entry.split('/');
    if (of case [final table, final row]) {
      _recentRows[page] = (table: table, row: row);
    }
    return page;
  }

  void _followMoved() {
    if (open.value case OpenPage(
      :final page,
      rowOf: final table?,
      :final row?,
    )) {
      if (rowPages[page] case final place?
          when place.table != table || place.row != row) {
        open.value = .rowPage(
          place.area,
          page,
          table: place.table,
          row: place.row,
        );
      }
    }
  }

  void _opened() {
    if (_failures.isNotEmpty) {
      _failures.removeWhere((resource, _) => resource is! Reread);
      _problem.show(_failures);
    }
    clearViewStatus();
    _wanted = null;
    _followMoved();
    final page = open.value?.page;
    if (open.value?.table != null ||
        page == null ||
        page.isEmpty ||
        unsaved.holds(page)) {
      return;
    }
    if (open.value case OpenPage(rowOf: final table?, :final row?)) {
      _recentRows[page] = (table: table, row: row);
    }
    visited(page);
  }

  void visited(String page) {
    if (recent.value.firstOrNull == page) return;
    final next = _latest(page, recent.value);
    _recentRows.removeWhere((id, _) => !next.contains(id));
    recent.value = next;
    _remember(
      'recent',
      [
        for (final page in recent.value)
          switch (_recentRows[page]) {
            (:final table, :final row) => '$page/$table/$row',
            null => page,
          },
      ].join(','),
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

  bool Function() agentAnswers = () => false;

  void Function(String draft)? get askAnswering =>
      agentAnswers() ? askLiquid : null;

  Future<void> Function(String request)? askTide;

  final _problem = _ReadProblem();
  ValueListenable<String?> get problem => _problem;

  final _places = <String, Map<String, BridgePlacement>>{};

  Iterable<BridgePlacement> placements(String area) =>
      _places[area]?.values ?? const [];

  BridgePlacement? placement(BridgeTable table) =>
      _places[table.area]?[table.id];

  String tablePath(BridgeTable table, {bool area = true}) {
    var place = placement(table);
    final names = <String>[];
    final seen = <String>{table.id};
    while (place?.row != null) {
      final row = rowPages[place!.row!.page];
      if (row == null) break;
      final owner = tables.value.byId(row.table);
      if (owner == null || !seen.add(owner.id)) break;
      names.addAll([titled(row.title), titled(owner.name)]);
      place = placement(owner);
    }
    return pagePath(table.area, place?.parent, includeArea: area, names: names);
  }

  String pagePath(
    String id,
    String? parent, {
    bool includeArea = true,
    List<String>? names,
  }) {
    names ??= [];
    final tree = pages(id).value;
    for (
      var page = tree.byId(parent);
      page != null;
      page = tree.byId(page.parent)
    ) {
      names.add(titled(page.title));
    }
    if (includeArea) names.add(areaName(id));
    return names.reversed.join(' › ');
  }

  final _trees = <String, ValueNotifier<List<BridgePage>>>{};
  final _treeReads = <String, Reread>{};
  final _keptPages = <String, KeptRead<BridgePage>>{};
  final _treeStale = <String>{};
  var _stamp = 0;
  final _touched = <String, int>{};
  final _writing = <String, int>{};
  final _unlisted = <String, String>{};
  final _renamedPages = <String, Set<String>>{};
  final _staleTitles = <String, String>{};
  final _followed = <StreamSubscription<BridgeChange>>[];
  Future<void> _applied = Future.value();
  Future<void>? _changing;
  Future<void> _typingAlongside = Future.value();
  bool _disposed = false;
  bool get closed => _disposed;

  ValueListenable<List<BridgePage>> pages(String area) =>
      _trees.putIfAbsent(area, () => ValueNotifier(const []));

  final _sources = <String, ValueNotifier<List<BridgeSource>>>{};
  final _placedSources = <String, ValueNotifier<List<BridgeSource>>>{};

  ValueListenable<List<BridgeSource>> sources(String area) =>
      _sources.putIfAbsent(area, () => ValueNotifier(const []));

  ValueListenable<List<BridgeSource>> placedSources(String area) =>
      _placedSources.putIfAbsent(area, () => ValueNotifier(const []));

  final goneSources = ValueNotifier(const <String>{});

  late final sourceFiles = SourceFiles(this);

  Future<void> pickSource(
    String area, {
    String? parent,
    bool Function()? here,
    bool folder = false,
  }) async {
    final path = folder
        ? await SourcePlatform.pickFolder()
        : (await SourcePlatform.pick()).firstOrNull;
    if (path == null) return;
    await addSource(area, parent: parent, path: path, here: here);
  }

  Future<void> addSource(
    String area, {
    String? parent,
    required String path,
    bool Function()? here,
  }) async {
    final added = unsaved.opening(area, here);
    try {
      final source = await track(
        edited(workspace.addSource(area: area, parent: parent, path: path)),
      );
      added(
        .source(area, source),
        'Added “${path.split(Platform.pathSeparator).last}”.',
      );
    } on Object catch (error) {
      report('Liquid did not add this Source: $error');
    }
  }

  Future<void> addRepositories(
    String area, {
    String? parent,
    required List<SourceRepository> repositories,
    required List<String> hosts,
    bool Function()? here,
  }) async {
    final added = unsaved.opening(area, here);
    try {
      final sources = await track(
        workspace.addRepositories(
          area: area,
          parent: parent,
          repositories: repositories,
        ),
      );
      for (final (at, source) in sources.indexed) {
        await workspace.setReadThrough(sourceId: source, host: hosts[at]);
      }
      final names = [
        for (final repository in repositories)
          '${repository.owner}/${repository.name}',
      ];
      added(
        .ofSource(area, sources.first, .repository),
        names.length == 1
            ? 'Added “${names.single}”.'
            : 'Added ${names.length} repositories.',
      );
    } on Object catch (error) {
      report('Liquid did not add these repositories: $error');
    }
  }

  String? areaOfPage(String page) {
    for (final area in areas.value) {
      if (pages(area.id).value.any((known) => known.id == page)) return area.id;
    }
    return rowPages[page]?.area;
  }

  Future<void> openPassage(
    String page,
    String id, {
    required bool comment,
    PageMatch? find,
    int? offset,
    bool aside = false,
  }) async {
    final inputs = pendingPlacementsDropped.value;
    final opened = await openPageById(page, aside: aside);
    if (find != null && pendingPlacementsDropped.value != inputs) return;
    if (comment) {
      commentReveal.value = opened ? (page: page, comment: id) : null;
    } else {
      reveal.value = opened
          ? (page: page, block: id, offset: offset, find: find)
          : null;
    }
  }

  Future<bool> openPageById(String page, {bool aside = false}) async {
    if (rowPages[page] case final place?) {
      openRowPage(place, aside: aside);
      return true;
    }
    if (areaOfPage(page) case final area?) {
      void show() => open.value = OpenPage(area, page);
      aside ? openNew(show) : show();
      return true;
    }
    return _whenFound(
      _Wanted((place, _) => place.page == page, aside: aside),
      () => rowPages.find(page),
    );
  }

  _Wanted? _wanted;

  Future<bool> _whenFound(
    _Wanted wanted,
    Future<BridgeRowPage?> Function() read,
  ) async {
    _wanted = wanted;
    try {
      return await read() != null;
    } finally {
      if (_wanted == wanted) _wanted = null;
    }
  }

  void _openWanted(BridgeRowPage place, RowOf? asked) {
    final wanted = _wanted;
    if (wanted == null || !wanted.is_(place, asked)) return;
    _wanted = null;
    openRowPage(place, aside: wanted.aside, write: wanted.write);
  }

  void openRowPage(
    BridgeRowPage place, {
    bool aside = false,
    bool write = false,
  }) {
    rowPages.learn(place);
    void show() => open.value = .rowPage(
      place.area,
      place.page,
      table: place.table,
      row: place.row,
      fresh: write,
    );
    aside ? openNew(show) : show();
  }

  ({String page, String table, String row})? _left;

  void leftFor(String page, String table, String row) =>
      _left = (page: page, table: table, row: row);

  String? returnsTo(String page, String table) {
    final left = _left;
    if (left == null || left.page != page || left.table != table) return null;
    _left = null;
    return left.row;
  }

  Future<void> openAppRow(AppEntry app, String href) async {
    final row = href.split('/').last;
    try {
      final found = await _whenFound(
        _Wanted((place, _) => place.row == row),
        () => rowPages.ofApp(app.page, app.id, href),
      );
      if (!found) {
        report('This row was deleted, moved or is no longer available.');
      }
    } on Object catch (error) {
      report('Liquid did not open this row: $error');
    }
  }

  Future<void> openRow(
    String table,
    String row, {
    bool aside = false,
    bool write = false,
  }) async {
    if (rowPages.known(table, row) case final place?) {
      openRowPage(place, aside: aside, write: write);
      return;
    }
    try {
      final found = await _whenFound(
        _Wanted(
          (_, asked) => asked == (table: table, row: row),
          aside: aside,
          write: write,
        ),
        () => rowPages.read(table, row),
      );
      if (!found) report('This row was deleted.');
    } on Object catch (error) {
      report('Liquid did not open this row: $error');
    }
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
      open.value = .repository(area, source, list, tab: tab);
    }
    return area != null;
  }

  Future<void> importMarkdown(
    String area, {
    String? parent,
    required List<String> paths,
    bool Function()? here,
  }) async {
    final added = unsaved.opening(area, here);
    try {
      final page = await track(
        edited(
          workspace.importMarkdown(area: area, parent: parent, paths: paths),
        ),
      );
      final name = paths.length == 1
          ? '“${paths.single.split(Platform.pathSeparator).last}”'
          : '${paths.length} items';
      added(OpenPage(area, page), 'Imported $name.');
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
      if (_disposed) return;
      sourceFiles.find(source);
      _located.add(source);
    } on Object catch (error) {
      return report('Liquid did not use this file: $error');
    }
    try {
      await workspace.sourceChanged(sourceId: source);
    } on Object catch (error) {
      report(
        'Liquid uses this file now, but did not compute again what reads it: '
        '$error',
      );
    }
  }

  Future<void> removeSource(String source) async {
    if (open.value?.source == source) _leave(null);
    repositoryLists.drop(source);
    try {
      final gone = goneSources.value.contains(source);
      final action = await edited(workspace.removeSource(sourceId: source));
      inform(
        gone ? 'Deleted the Source placeholder' : 'Moved the Source to Trash',
        undo: _undoOf([action]),
      );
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
    SourceRepository repository,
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

  String areaName(String area) => areas.value.byId(area)?.name ?? '';

  Set<String> branchOf(String area, String page) {
    final tree = pages(area).value;
    final at = tree.indexWhere((known) => known.id == page);
    final branch = {if (at >= 0) page};
    for (final known in tree.skip(at + 1)) {
      if (branch.contains(known.parent)) branch.add(known.id);
    }
    return branch;
  }

  Future<bool> deletePage(
    String area,
    String page, [
    List<String>? named,
  ]) async {
    final tree = pages(area).value;
    final at = tree.indexWhere((known) => known.id == page);
    if (at < 0) return true;
    final visible = visiblePages(area);
    final above = visible.indexWhere((known) => known.id == page);
    final branch = branchOf(area, page);
    final next = above > 0
        ? visible[above - 1]
        : visible.where((known) => !branch.contains(known.id)).firstOrNull;
    final BridgePage(:title, :template) = tree[at];
    final what = template ? 'template' : 'Page';
    final BridgeApplied deleted;
    try {
      deleted = await apply(mutation(.deletePage, page: page, named: named));
    } on Object catch (error) {
      report('Liquid did not delete this $what: $error');
      return true;
    }
    if (deleted.action.isEmpty) return false;
    underKey(
      true,
      now: () => branch.contains(open.value?.page),
      write: () => _leave(next == null ? null : OpenPage(area, next.id)),
    );
    _notify(
      .info,
      'Moved the $what “${title.isEmpty ? 'Untitled' : title}” to Trash',
      undo: undoFor(deleted),
    );
    return true;
  }

  void restored(String name, BridgeReturned returned) => inform(
    [
      'Restored “$name”.',
      ?undoNotice(returned.left, went: returned.went, done: null),
    ].join(' '),
    undo: _undoOf([returned.action]),
  );

  void deletedRow(BridgeRowPage place, BridgeApplied deleted) {
    final title = place.title.isEmpty ? 'Untitled' : place.title;
    underKey(
      place.page,
      now: () => open.value?.page,
      write: () => _leave(.table(place.table)),
    );
    _notify(
      .info,
      place.written ? 'Deleted “$title” with its Page' : 'Deleted “$title”',
      undo: undoFor(deleted),
    );
  }

  Future<void> moveEntry(
    String id, {
    String? parent,
    String? after,
    String? afterTable,
    bool table = false,
    bool first = false,
  }) async {
    try {
      await track(
        apply(
          mutation(
            table ? .moveTable : .movePage,
            page: table ? null : id,
            block: table ? id : null,
            parent: parent,
            after: after,
            afterTable: afterTable,
            last: !first,
          ),
        ),
      );
    } on Object catch (error) {
      report('Liquid did not move this ${table ? 'Table' : 'Page'}: $error');
    }
  }

  void _notify(
    NoticeLevel level,
    String text, {
    VoidCallback? undo,
    VoidCallback? open,
    String? openLabel,
    Future<void>? until,
  }) {
    if (_disposed) return;
    final sink = _sink;
    if (sink == null) {
      _queued.add((level, text));
      return;
    }
    sink(
      level,
      text,
      undo: undo,
      open: open,
      openLabel: openLabel,
      until: until,
    );
  }

  void report(String problem) => _notify(.error, problem);

  Future<void> told(Future<String?> opening) async {
    if (await opening case final failure?) {
      report('Liquid could not open it: $failure');
    }
  }

  final _failures = <Object?, String>{};

  VoidCallback? get retryRead => switch (_failures.keys.lastOrNull) {
    final Reread read => () => unawaited(_guarded(read)),
    _ => null,
  };

  void readFailed(Object error) => readFailedFor(null, error);

  void readFailedFor(Object? resource, Object error) {
    if (_disposed) return;
    _failures.remove(resource);
    _failures[resource] =
        'Liquid could not read the Workspace, so what shows may be out of date: $error';
    _problem.show(_failures);
  }

  void readSucceeded(Object? resource) {
    if (!_disposed && _failures.remove(resource) != null) {
      _problem.show(_failures);
    }
  }

  late final newDay = NewDay(
    () => unawaited(workspace.dayBegan().onError(_missedDay)),
  );

  void _missedDay(Object error, StackTrace _) => readFailed(error);

  Map<String, List<BridgeCell>> newRowValues(List<BridgeFilter> filters) => {
    for (final found in valuesThatStay(
      filters: filters,
      weekBegins: weekBegins,
    ))
      found.field: found.values,
  };

  Future<BridgeAnswer> read(BridgeQuery asked) async {
    final answer = await workspace.query(query: asked);
    readSucceeded(asked);
    pendingValues.read(answer);
    return answer;
  }

  late final pendingValues = PendingValues(
    () => _closing,
    () => track(_readNamed()),
    (at, field) async {
      final answer = await read(query(.rows, block: at.table, row: at.row));
      final row = answer.rows.where((row) => row.id == at.row).firstOrNull;
      return row == null
          ? null
          : (answer.revision, cellOf(row, field) ?? emptyValue);
    },
    turn,
    track,
  );

  final setups = <String, SetupQueue>{};

  Future<List<(String, BridgeView)>> viewsOfPages() async {
    final found = <(String, BridgeView)>[];
    for (final area in areas.value) {
      for (final page in pages(area.id).value.take(50)) {
        final views = (await read(query(.views, page: page.id))).views;
        found.addAll([for (final view in views) (page.id, view)]);
      }
    }
    return found;
  }

  Future<void> get settled => Future.wait([?input, _applied]);

  Future<BridgeApplied> apply(
    BridgeMutation change, {
    bool inTurn = false,
    bool retryText = false,
    bool Function(Object error)? shouldReport,
  }) {
    var stored = true;
    if (change.page case final page? when unsaved.holds(page)) {
      unawaited(
        unsaved.store(page).then((_) {}, onError: (_) => stored = false),
      );
    }
    Future<BridgeApplied> write() {
      if (change.kind != .setAutomationOn || !change.on_) {
        return _applyIn(change);
      }
      return workspace.automationDenial(automation: change.automation!).then((
        denial,
      ) {
        if (denial != null) throw 'The Role does not allow every step.';
        return _applyIn(change);
      });
    }

    return (inTurn
            ? write()
            : _enter(
                write,
                retryText: retryText,
                typing: change.kind == .editSection,
              ))
        .then(
          (applied) {
            ran(applied.ran);
            return applied;
          },
          onError: (Object error) {
            if (!retryText && stored && (shouldReport?.call(error) ?? true)) {
              refused(error);
            }
            throw error;
          },
        );
  }

  void refused(Object error) => _closing
      ? _unsaved = '$error'
      : report('Liquid did not save this change: $error');

  Future<BridgeApplied> _applyIn(BridgeMutation change) {
    final applying = workspace.apply(mutation: change);
    return change.kind == .followConversationTitle
        ? applying
        : edited(applying);
  }

  Future<T> direct<T>(
    Future<T> Function(LiquidWorkspace workspace) change,
    BridgeApplied? Function(T done) applied, {
    bool inTurn = false,
  }) => inTurn
      ? _written(change, applied)
      : turn(() => _written(change, applied));

  Future<T> turn<T>(Future<T> Function() work) => track(_enter(work));

  Future<T> _enter<T>(
    Future<T> Function() work, {
    bool retryText = false,
    bool typing = false,
    bool beside = false,
  }) {
    if (_ended) return .error('this Workspace is closed');
    final alongside = typing && identical(_applied, _changing);
    late final Future<void> saved;
    final done = (alongside ? _typingAlongside : _applied).then((_) async {
      if (!beside) return work();
      _changing = saved;
      final slow = Completer<void>();
      void tell() {
        if (!slow.isCompleted) slow.complete();
      }

      _typingAlongside = slow.future;
      working.addListener(tell);
      try {
        return await work();
      } finally {
        working.removeListener(tell);
        tell();
        _changing = null;
      }
    });
    saved = done.then<void>(
      (_) {},
      onError: (Object error) {
        if (!retryText) _unsaved ??= '$error';
      },
    );
    if (alongside) {
      _typingAlongside = saved;
      _applied = _changing = Future.wait([_applied, saved]).then((_) {});
    } else {
      _applied = saved;
    }
    return done;
  }

  Future<T> _written<T>(
    Future<T> Function(LiquidWorkspace workspace) change,
    BridgeApplied? Function(T done) applied,
  ) async {
    final done = await edited(change(workspace));
    ran(applied(done)?.ran ?? const []);
    return done;
  }

  Future<T> inTurn<T>(
    String text,
    Future<T> Function(WriteInTurn write) work, {
    String Function()? told,
    VoidCallback? cancel,
  }) => track(
    _enter(
      () => _slowly(text, () => work(_written), told: told, cancel: cancel),
      beside: cancel != null,
    ),
  );

  Future<OpenPage?> start({bool show = true}) async {
    await _loadLayout();
    await _loadRecent();
    await Future.wait([keptTabs.load(), favorites.load()]);
    unawaited(seamLights.load());
    await agentWork.start();
    final areas = Reread(_readAreas);
    _listen(const BridgeResource(kind: .areas), areas);
    final tables = Reread(_readTables);
    _listen(const BridgeResource(kind: .tables), tables);
    _listen(const BridgeResource(kind: .apps), Reread(readApps));
    final automations = Reread(_readAutomations);
    _listen(const BridgeResource(kind: .automations), automations);
    _listen(const BridgeResource(kind: .starts), Reread(readStarts));
    unawaited(localModel.offers.read());
    _listen(
      const BridgeResource(kind: .localModel),
      Reread(localModel.readModel),
    );
    _listen(const BridgeResource(kind: .asks), Reread(_readAsks));
    _listen(const BridgeResource(kind: .roles), Reread(_readRoles));
    _listen(const BridgeResource(kind: .workspace), Reread(_readNamed));
    _listen(const BridgeResource(kind: .reviews), Reread(_readReviews));
    _listen(const BridgeResource(kind: .templates), Reread(templates.read));
    final first = await workspace.query(query: query(.areas));
    if (first.count == 0) {
      final private = await apply(mutation(.createArea, text: 'Private'));
      final id = newId();
      await apply(mutation(.createPage, area: private.area!, text: '', id: id));
      return OpenPage(private.area!, id, fresh: true);
    }
    if (!show || keptTabs.tabs.isNotEmpty) return null;
    final area = first.areas.first.id;
    final pages = await workspace.query(query: query(.pages, area: area));
    return switch (pages.pages.firstOrNull) {
      final page? => OpenPage(area, page.id),
      null => null,
    };
  }

  void newPage(String area, {String? parent}) =>
      unsaved.start(area, parent: parent);

  Future<void> addTable(String page) async => unsaved.holds(page)
      ? await unsaved.store(page, table: newId())
      : await apply(mutation(.addDatabaseBlock, page: page, text: ''));

  Future<BridgeApplied> created(
    String id,
    BridgeMutation change, {
    bool Function(Object error)? shouldReport,
  }) {
    final made = apply(change, shouldReport: shouldReport);
    trackPage(id, made.then<void>((_) {}));
    return made;
  }

  bool offersThisRow(String page, String? linked) =>
      linked != null &&
      (rowPages[page]?.table == linked || templates.holdingPage(page) == page);

  Future<BridgeApplied?> makePage(
    String area,
    BridgeMutation Function(String id) change, {
    required String refused,
  }) async {
    final id = newId();
    final made = created(id, change(id), shouldReport: unreported);
    openNew(() => open.value = OpenPage(area, id));
    try {
      return await made;
    } on Object catch (error) {
      report('$refused: $error');
      return null;
    }
  }

  Future<void> duplicatePage(String page) async {
    final area = areaOfPage(page);
    if (area == null) return;
    await makePage(
      area,
      (id) => mutation(.duplicatePage, page: page, on: false, id: id),
      refused: 'Liquid did not duplicate this Page',
    );
  }

  Future<void> newTable(String area) async {
    final id = newId();
    final made = created(
      id,
      mutation(.createTable, area: area, text: '', id: id),
    );
    openNew(() => openTable(id));
    await made;
  }

  OpenPage? _back;

  int _rowReveals = 0;

  void openTable(String table, {String? row, BridgeFilter? filter}) {
    if (open.value case final page? when page.table == null) _back = page;
    open.value = .table(
      table,
      row: row,
      filter: filter,
      rowReveal: row == null ? null : ++_rowReveals,
    );
  }

  Future<bool> deleteTable(String table, List<String> named) async {
    final name = titled(tables.value.byId(table)?.name);
    final deleted = await apply(
      mutation(.deleteTable, block: table, named: named),
    );
    if (deleted.action.isEmpty) return false;
    underKey(table, now: () => open.value?.table, write: () => _leave(_back));
    _notify(.info, 'Moved the Table “$name” to Trash', undo: undoFor(deleted));
    return true;
  }

  Future<int> _readNamed() async {
    final answer = await read(query(.workspace));
    if (answer.unsaved case final why?) {
      report('Liquid did not save this change: $why');
    }
    if (!_disposed) {
      named.value = (name: answer.text ?? '', icon: answer.icon ?? '');
    }
    return answer.revision;
  }

  Future<void> renameWorkspace(String name) =>
      apply(mutation(.renameWorkspace, text: name));

  Future<String> createArea(String name, {String? id}) async =>
      (await apply(mutation(.createArea, text: name, id: id))).area!;

  Future<void> renameArea(String area, String name) =>
      apply(mutation(.renameArea, area: area, text: name));

  Future<void> setWorkspaceIcon(String icon) =>
      apply(mutation(.setWorkspaceIcon, text: icon));

  Future<void> _readTables() async {
    final read = <BridgeTable>[];
    var count = 0;
    do {
      final answer = await this.read(query(.tables, start: read.length));
      count = answer.count;
      if (answer.tables.isEmpty) break;
      read.addAll(answer.tables);
    } while (read.length < count);
    if (_disposed) return;
    tablesRead = true;
    tables.value = read;
  }

  Future<void> _readRoles() async {
    final answer = await read(query(.roles));
    final agents = await read(query(.agentRoles));
    if (!_disposed) {
      roles.value = answer.roles;
      agentRoles.value = agents.agentRoles;
    }
  }

  Future<void> readApps() async {
    final answer = await read(query(.apps));
    if (_disposed) return;
    appsRead = true;
    apps.value = answer.apps;
    await agentWork.watchApps(answer.apps);
  }

  Future<(BridgeApp, bool)> appViewSummary(String page, BridgeView view) async {
    unawaited(_summaries.remove(view.block));
    final answer = await read(
      query(.app, page: page, block: view.block, view: view.id),
    );
    return (answer.app!, answer.count == 1);
  }

  Future<BridgeApp> appSummary(AppEntry app, {bool fresh = false}) {
    if (fresh) _summaries.remove(app.id);
    return _summaries.putIfAbsent(app.id, () async {
      try {
        final answer = await read(query(.app, page: app.page, block: app.id));
        return answer.app!;
      } on Object {
        _summaries.remove(app.id);
        rethrow;
      }
    });
  }

  Future<BridgeApp?> agentDraft(AppEntry app) async {
    unawaited(_summaries.remove(app.id));
    final asked = query(.appDraft, page: app.page, block: app.id);
    return (await read(asked)).app;
  }

  Timer? _due;
  final _dated = <String, StreamSubscription<BridgeChange>>{};
  late final _checks = Reread(_checkDue);
  bool _scheduled = false;

  void checkDue() {
    if (_scheduled && !_disposed) unawaited(track(_checks()));
  }

  Future<void> _checkDue() async {
    if (!_scheduled || _disposed) return;
    _due?.cancel();
    var delay = const Duration(minutes: 1);
    try {
      final (results, next) = await workspace.runDue();
      if (_disposed) return;
      ran(results);
      if (next != null) {
        final left = DateTime.fromMillisecondsSinceEpoch(next * 1000)
            .difference(DateTime.now());
        if (left < delay) delay = left;
      }
    } on Object catch (error) {
      if (!_disposed) readFailed(error);
    }
    if (_scheduled && !_disposed) _due = Timer(delay, checkDue);
  }

  Future<BridgeWorkspaceAutomation> automationNow(String id) async =>
      (await read(query(.automations))).automations
          .firstWhere((kept) => kept.id == id);

  Future<void> _readAutomations() async {
    final answer = await read(query(.automations));
    if (_disposed) return;
    automations.value = answer.automations;
    _scheduled = answer.automations.any(
      (a) => a.on_ && a.setup.trigger?.minute != null,
    );
    final tables = {
      for (final rule in answer.automations)
        if (rule.on_ && rule.setup.trigger?.kind == BridgeTriggerKind.dateComes)
          rule.setup.trigger!.table,
    };
    for (final table in _dated.keys.toSet().difference(tables)) {
      unawaited(_dated.remove(table)!.cancel());
    }
    for (final table in tables) {
      _dated.putIfAbsent(
        table,
        () => follow(
          workspace,
          BridgeResource(kind: .table, block: table),
        ).listen((_) => checkDue(), onError: readFailed),
      );
    }
    _due?.cancel();
    checkDue();
  }

  Future<void> rename(String page, String title, {int version = 0}) {
    if (unsaved.holds(page)) {
      return title.isEmpty ? Future.value() : unsaved.store(page, title: title);
    }
    _writing[page] = (_writing[page] ?? 0) + 1;
    _touched[page] = ++_stamp;
    if (areaOfPage(page) case final area?) {
      _retitle(area, page, title);
    } else {
      _unlisted[page] = title;
    }
    return apply(
      mutation(.renamePage, page: page, text: title, version: version),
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
    spelling: page.spelling,
    template: page.template,
    protected: page.protected,
  );

  Future<void> setPageIcon(String page, String icon) =>
      apply(mutation(.setPageIcon, page: page, text: icon));

  Future<void> setTableIcon(String table, String icon) =>
      apply(mutation(.setTableIcon, block: table, text: icon));

  BridgePage? _listed(String page) =>
      _trees.values.expand((tree) => tree.value).byId(page);

  String titleOf(String page) =>
      _listed(page)?.title ?? rowPages[page]?.title ?? '';

  final _undoButtons = <VoidCallback, List<String>>{};
  ValueChanged<VoidCallback>? withdrawUndo;

  VoidCallback? undoFor(BridgeApplied? applied) => _undoOf([?applied?.action]);

  VoidCallback? _undoOf(List<String> made) {
    final actions = [...made.where((action) => action.isNotEmpty)];
    if (actions.isEmpty) return null;
    if (_undoButtons.length >= noticeLimit) {
      _undoButtons.remove(_undoButtons.keys.first);
    }
    void undo() => unawaited(revertChanges(actions, undoes: true));
    _undoButtons[undo] = actions;
    return undo;
  }

  void inform(
    String text, {
    VoidCallback? undo,
    VoidCallback? open,
    String? openLabel,
  }) => _notify(.info, text, undo: undo, open: open, openLabel: openLabel);

  void tellRows(
    String Function(String rows) told, {
    required int rows,
    required int left,
    required List<String> actions,
  }) {
    if (rows <= 0 && left == 0) return;
    inform(
      [
        if (rows > 0) told(counted(rows, 'row')),
        if (left > 0)
          '${counted(left, 'row')} left the View in the meantime and stayed as '
              '${left == 1 ? 'it was' : 'they were'}',
      ].join('. '),
      undo: _undoOf(actions),
    );
  }

  String iconOf(String page) => _listed(page)?.icon ?? '';

  Future<void> readPages(String area) {
    _treeStale.add(area);
    final reread = _treeReads[area];
    if (reread == null) return Future.value();
    return reread().then((_) => readSucceeded(reread));
  }

  void followArea(String area) {
    if (_treeReads.containsKey(area) || _disposed) return;
    pages(area);
    _listenPages(area);
  }

  void _listen(BridgeResource resource, Reread reread) {
    _followed.add(
      follow(
        workspace,
        resource,
      ).listen((_) => unawaited(_guarded(reread)), onError: readFailed),
    );
  }

  Future<void> _guarded(Reread reread) async {
    try {
      await reread();
      readSucceeded(reread);
    } on Object catch (error) {
      readFailedFor(reread, error);
    }
  }

  Future<void> _readAreas() async {
    final read = <BridgeArea>[];
    var count = 0;
    do {
      final answer = await this.read(query(.areas, start: read.length));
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
    final reread = _treeReads[area] = Reread(() => _readPages(area));
    _followed.add(
      follow(workspace, BridgeResource(kind: .pages, area: area)).listen((
        change,
      ) {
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
    final unlisted = _unlisted.remove(read.id);
    if (!_holdsTitle(read.id, since)) return read;
    final title = _trees[area]!.value.byId(read.id)?.title ?? unlisted;
    if (title == null || title == read.title) return read;
    _staleTitles[read.id] = area;
    if (!_writing.containsKey(read.id)) _rereadStale(read.id);
    return _titled(read, title);
  }

  void _rereadStale(String page) {
    if (_staleTitles.remove(page) case final area?) {
      _renamedPages.putIfAbsent(area, () => {}).add(page);
      unawaited(_guarded(_treeReads[area]!));
    }
  }

  Future<void> _readPages(String area) async {
    final since = _stamp;
    if (!_treeStale.remove(area) && !_failures.containsKey(_treeReads[area])) {
      for (final page in _renamedPages.remove(area) ?? const <String>{}) {
        final answer = await this.read(query(.pages, area: area, page: page));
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
    final kept = _keptPages[area] ??= KeptRead(
      workspace.pagesReader(area: area),
      (part) {
        pendingValues.note(part.revision, part.pages);
        return part.pages;
      },
    );
    final read = await kept();
    final places = <String, BridgePlacement>{};
    var start = 0;
    while (true) {
      final answer = await this.read(
        query(.library_, area: area, start: start),
      );
      for (final place in answer.library_) {
        places[place.id] = place;
      }
      start += answer.library_.length;
      if (start >= answer.count || answer.library_.isEmpty) break;
    }
    final placed = await workspace.sources(area: area);
    if (_disposed) return;
    _places[area] = places;
    final rows = [for (final place in places.values) ?place.row];
    rowPages.show(area, {for (final row in rows) row.page});
    rows.forEach(rowPages.learn);
    _trees[area]!.value = [
      for (final page in read) _heldTitle(area, page, since),
    ];
    placedSources(area);
    _placedSources[area]!.value = placed;
    sources(area);
    _sources[area]!.value = [
      for (final source in placed)
        if (!source.gone) source,
    ];
    final gone = {
      for (final placed in _placedSources.values)
        for (final source in placed.value)
          if (source.gone) source.id,
    };
    if (!setEquals(gone, goneSources.value)) goneSources.value = gone;
    _forgetFiles();
  }

  final finishing = Finishing();
  var commentDrafts = <Object, CommentDraft>{};

  bool get quitting => _quitting;
  bool _quitting = false;
  bool _closing = false;
  ({List<Object?> fields, _DraftFailure? drafts})? _leaving;
  _DraftFailure? _failedDrafts;
  Completer<void>? _leaveOffer;
  bool _ended = false;
  String? _unsaved;

  Future<void> saveDrafts(PageDrafts drafts) async {
    final before = _closing ? drafts.revisions : null;
    try {
      await drafts.keep();
    } on Object catch (error) {
      if (_closing && before != null) {
        _failedDrafts = (error: '$error', revisions: before, store: drafts);
      } else {
        refused(error);
      }
    }
  }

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

  Future<bool> mayClose(VoidCallback leave) async {
    _leaveOffer?.complete();
    _leaveOffer = null;
    final accepted = _leaving;
    _leaving = null;
    _quitting = _closing = true;
    _unsaved = null;
    _failedDrafts = null;
    final failed = finishing.run();
    await _finishText();
    await _emptied();
    _quitting = _closing = false;
    final seen = pendingValues.refusals;
    final drafts = _failedDrafts;
    _failedDrafts = null;
    final why = {
      if (drafts != null &&
          (accepted?.drafts?.error != drafts.error ||
              !listEquals(accepted?.drafts?.revisions, drafts.revisions) ||
              !listEquals(drafts.revisions, drafts.store.revisions)))
        drafts.error,
      if (failed.isNotEmpty && !listEquals(accepted?.fields, failed))
        'a value you typed does not fit its field',
      ?_unsaved,
      ...seen.values,
    };
    if (why.isEmpty) {
      if (heldText.every((draft) => draft.told)) return true;
      for (final draft in heldText) {
        draft.told = true;
      }
      report('Some text is not saved. Leave again to go without it.');
      return false;
    }
    if (heldText.isNotEmpty) why.add('Some text is not saved.');
    final offer = _leaveOffer = Completer<void>();
    _notify(
      .error,
      'This Workspace stays open, as not everything is saved: ${why.join('\n')}',
      until: offer.future,
      open: () {
        if (_disposed || offer.isCompleted) return;
        offer.complete();
        _leaveOffer = null;
        pendingValues.discardSeen(seen);
        if (pendingValues.refusals.isNotEmpty) {
          unawaited(mayClose(leave));
          return;
        }
        _leaving = (fields: failed, drafts: drafts);
        leave();
      },
      openLabel: leaveUnsavedLabel,
    );
    return false;
  }

  Future<void> _finishText() async {
    await input;
    _retryText();
    await input;
  }

  Future<void> drain() async {
    _quitting = true;
    final model = localModel.close();
    finishing.run();
    await _finishText();
    heldText.clear();
    await model;
    await _emptied(last: true);
  }

  Future<void> _emptied({bool last = false}) async {
    Future<void> seen;
    do {
      await Future.wait([..._tracked]);
      seen = _applied;
      await seen;
    } while (!identical(seen, _applied) || _tracked.isNotEmpty);
    _ended = last;
  }

  Future<void> dispose() async {
    _disposed = true;
    _leaveOffer?.complete();
    final followed = [..._followed, ..._dated.values];
    _followed.clear();
    await Future.wait(followed.map((subscription) => subscription.cancel()));
    rowPages.dispose();
    areas.dispose();
    repositoryLists.dispose();
    pendingPlacementsDropped.dispose();
    tables.dispose();
    templates.dispose();
    _due?.cancel();
    webEmbeds.dispose();
    automations.dispose();
    starts.dispose();
    localModel.dispose();
    roles.dispose();
    agentRoles.dispose();
    apps.dispose();
    history.dispose();
    edits.dispose();
    pendingValues.dispose();
    _filterNotice?.complete();
    selectedCells.dispose();
    working.dispose();
    reviews.dispose();
    named.dispose();
    favorites.dispose();
    folded.dispose();
    open.dispose();
    _problem.dispose();
    for (final tree in _trees.values) {
      tree.dispose();
    }
    for (final sources in [..._sources.values, ..._placedSources.values]) {
      sources.dispose();
    }
    goneSources.dispose();
    agentWork.dispose();
    sourceFiles.dispose();
    await _located.close();
    await _rereads.close();
  }
}
