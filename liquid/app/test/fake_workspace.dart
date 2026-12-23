import 'dart:async';
import 'dart:convert';

import 'package:flutter/foundation.dart';
import 'package:flutter_rust_bridge/flutter_rust_bridge_for_generated.dart'
    show PlatformInt64;

import 'package:liquid/src/rust/api/automation.dart';
import 'package:liquid/src/rust/api/calculation.dart';
import 'package:liquid/src/rust/api/chart.dart';
import 'package:liquid/src/rust/api/comment.dart';
import 'package:liquid/src/rust/api/conversation.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/rust/api/history.dart';
import 'package:liquid/src/rust/api/joined.dart';
import 'package:liquid/src/rust/api/media.dart';
import 'package:liquid/src/rust/api/replica.dart';
import 'package:liquid/src/rust/api/role.dart';
import 'package:liquid/src/rust/api/source.dart';
import 'package:liquid/src/rust/api/drawing.dart';
import 'package:liquid/src/rust/api/markdown.dart';
import 'package:liquid/src/workspace/cell_values.dart' show numberValue;
import 'package:liquid/src/workspace/lookup.dart' show TitleField;
import 'package:liquid/src/workspace/workspace_state.dart' show mutation;
import 'package:liquid/src/rust/api/section.dart';
import 'package:liquid/src/rust/api/workspace.dart';

part 'fake_workspace_blocks.dart';
part 'fake_workspace_comments.dart';
part 'fake_workspace_joined.dart';
part 'fake_workspace_pages.dart';
part 'fake_workspace_queries.dart';
part 'fake_workspace_roles.dart';
part 'fake_workspace_tables.dart';
part 'fake_workspace_text.dart';

const canManage = '00000000000000000000000000000001';
const canEdit = '00000000000000000000000000000002';
const canView = '00000000000000000000000000000003';
const canComment = '00000000000000000000000000000004';

const everything = BridgeAllows(
  read: true,
  comment: true,
  propose: true,
  apply: true,
  approve: true,
  manage: true,
);

const nothing = BridgeAllows(
  read: false,
  comment: false,
  propose: false,
  apply: false,
  approve: false,
  manage: false,
);

BridgeRole _templateRole(
  String id,
  String name,
  BridgeTemplate template,
  BridgeAllows allows,
) => BridgeRole(
  id: id,
  template: template,
  setup: BridgeRoleSetup(
    name: name,
    grants: [BridgeGrant(kind: .workspace, allows: allows)],
    sensitive: BridgeSensitive.values,
  ),
);

BridgeAllows _allowing({bool comment = false, bool apply = false}) =>
    BridgeAllows(
      read: true,
      comment: comment,
      propose: false,
      apply: apply,
      approve: false,
      manage: false,
    );

class FakeWorkspace() implements LiquidWorkspace {
  @override
  bool isDisposed = false;

  String? offReason;

  String? linkReason;

  @override
  Future<String?> channelNotice() async => offReason;

  @override
  Future<String?> liqNotice() async => linkReason;

  @override
  String builtInAgent() => 'liquid-ai';

  @override
  void dispose() => isDisposed = true;
  String name = '';
  String icon = '';
  final areas = <BridgeArea>[];
  final pages = <String, List<BridgePage>>{};
  final applied = <BridgeMutation>[];
  final views = <String, List<BridgeView>>{};
  final texts = <String, String>{};
  final paraStyles = <String, List<BridgeTextStyle>>{};
  final paraIndents = <String, List<int>>{};
  final textMarks = <String, List<(int, int, BridgeMark)>>{};
  final inserted = <(String, String?, String)>[];
  final languages = <String, String>{};
  final files = <String, Uint8List>{};
  final attachments = <String, Uint8List>{};
  final media = <String, BridgeMedia>{};
  final saved = <String, Uint8List>{};
  Completer<void>? uploadGate;
  final databases = <String, BridgeDatabase>{};
  final rows = <String, List<BridgeRow>>{};
  final tables = <BridgeTable>[];
  final closed = <String>{};
  final _joined = <String, _Joined>{};
  final _mixed = <String>{};
  final whiteboards = <String, BridgeDrawing>{};
  final calculations = <String, List<BridgeLine>>{};
  final conversations = <String, BridgeConversation>{};
  final charts = <String, BridgeChartSetup>{};
  final chartPoints = <String, List<BridgeChartPoint>>{};
  final chartReaders = <String, List<BridgeResource>>{};
  final computed = <String, String>{};
  final dependents = <String, List<BridgeDependent>>{};
  final referenceNames = <String, String>{};

  String? chartSource(BridgeChartSetup setup) => switch (setup) {
    BridgeChartSetup(:final table?) => databases[table]?.name,
    BridgeChartSetup(:final page?, :final block?) =>
      views[page]?.where((view) => view.block == block).firstOrNull?.title,
    BridgeChartSetup(:final source?) => [
      for (final listed in sourceList.values) ...listed,
    ].where((known) => known.id == source && !known.gone).firstOrNull?.name,
    _ => null,
  };

  BridgeLine line(String id, BridgeLineSetup setup) {
    final formula = setup.formula.trim();
    final literal = RegExp(r'^"(.*)"$').firstMatch(formula);
    final value =
        computed[formula] ??
        (double.tryParse(formula) != null ? formula : literal?[1] ?? '');
    return BridgeLine(
      id: id,
      label: setup.label,
      formula: setup.formula,
      style: setup.style,
      value: value,
      kind: value.isEmpty
          ? .blank
          : value.startsWith('#')
          ? .error
          : double.tryParse(value) != null
          ? .number
          : .text,
      references: [
        for (final token in RegExp(r'\{[0-9a-f.]+\}').allMatches(formula))
          referenceNames[token[0]],
      ],
    );
  }

  var readBudget = 1 << 30;
  String? refuse;
  int refuseNext = 0;
  Set<BridgeMutationKind> refuseKinds = {};
  Completer<void>? gate;
  Completer<void>? ackGate;
  Set<BridgeMutationKind>? gatedKinds;
  Duration Function()? delay;
  final asked = <BridgeQuery>[];
  String? refuseQueries;
  BridgeQueryKind? refuseNextQuery;
  int? viewReadLimit;
  int get viewReads => asked.where((query) => query.kind == .views).length;
  List<Completer<void>>? deferred;
  Set<BridgeQueryKind> deferredKinds = BridgeQueryKind.values.toSet();
  final _followers = <int, (BridgeResource, StreamController<BridgeChange>)>{};
  final _seqs = <BridgeResource, int>{};
  int _ids = 5;

  void deferReads(BridgeQueryKind kind) {
    deferredKinds = {kind};
    deferred = [];
  }

  void resumeReads() {
    deferredKinds = {};
    for (final read in [...deferred!]) {
      read.complete();
    }
  }

  Set<BridgeResource> get followed => {
    for (final (resource, _) in _followers.values) resource,
  };

  String _id() => (_ids++).toRadixString(16).padLeft(32, '0');

  String _idOr(String? client) {
    final fresh = _id();
    return client ?? fresh;
  }

  @override
  Future<BridgeApplied> apply({required BridgeMutation mutation}) async {
    final applied = await _apply(mutation);
    await answered?.future;
    return applied;
  }

  final automations = <BridgeWorkspaceAutomation>[];
  final apps = <BridgeAppEntry>[];
  final appSummaries = <String, BridgeApp>{};
  List<BridgeRan> ranNext = const [];
  final pressed = <(String, String, String)>[];
  final tested = <String>[];

  List<BridgeRan> _takeRan() {
    final ran = ranNext;
    ranNext = const [];
    return ran;
  }

  @override
  Future<List<BridgeRan>> press({
    required String table,
    required String row,
    required String field,
  }) async {
    pressed.add((table, row, field));
    return _takeRan();
  }

  final startList = <BridgeStart>[];
  final startCalls = <String>[];
  final assignedRows = <(String, String), BridgeAssignedRow>{};
  BridgeWorker? previousWorker;
  String? staleStart;
  String? acceptFailure;
  BridgeTestMessage testMessageValue = const BridgeTestMessage(
    title: 'CSV export breaks',
    message: 'The message',
  );

  void ask(List<BridgeStart> starts) {
    startList.addAll(starts);
    _startsChanged();
  }

  void _startsChanged() => announce(const BridgeResource(kind: .starts));

  BridgeStart? _startOf(String id) =>
      startList.where((start) => start.id == id).firstOrNull;

  Object? startsError;
  Object? declineError;

  bool _setStart(
    String id,
    Set<BridgeStartState> from,
    BridgeStartState state, {
    String? thread,
    String? refused,
  }) {
    if (startsError case final error?) throw error;
    final start = _startOf(id);
    if (start == null || !from.contains(start.state)) return false;
    startList[startList.indexOf(start)] = BridgeStart(
      id: start.id,
      row: start.row,
      comment: start.comment,
      title: start.title,
      to: start.to,
      thread: thread ?? start.thread,
      state: state,
      refused: refused,
    );
    _startsChanged();
    return true;
  }

  @override
  Future<List<BridgeStart>> starts() async => [...startList];

  @override
  Future<void> confirmStarts({
    required List<String> confirmed,
    required List<String> declined,
  }) async {
    if (declined.isNotEmpty) {
      if (declineError case final error?) throw error;
    }
    for (final start in declined) {
      startCalls.add('drop $start');
      _startOf(start)?.thread == null
          ? _removeStart(start)
          : _setStart(start, {.asked}, .canceled);
    }
    for (final start in confirmed) {
      _setStart(start, {.asked}, .ready);
    }
  }

  @override
  Future<BridgeOrder?> startOrder({required String start}) async {
    final known = _startOf(start);
    if (known == null) return null;
    return BridgeOrder(
      title: known.title,
      message:
          'Row\nTitle: "${known.title}"\nAssignment: ${known.id}\n\n'
          'Task\nFix it',
      previous: previousWorker,
      stale: staleStart,
    );
  }

  @override
  Future<bool> sendStart({
    required String start,
    required String thread,
  }) async {
    startCalls.add('send $start');
    final other = _startOf(start)?.thread != thread;
    return _setStart(
      start,
      {.ready, if (!other) .sending},
      .sending,
      thread: thread,
    );
  }

  @override
  Future<bool> unsendStart({
    required String start,
    required String thread,
  }) async {
    startCalls.add('unsend $start');
    if (_startOf(start)?.thread != thread) return false;
    return _setStart(start, {.sending}, .ready);
  }

  @override
  Future<bool> refuseStart({
    required String start,
    required String reason,
  }) async {
    startCalls.add('refuse $start $reason');
    return _setStart(start, {.ready, .sending}, .refused, refused: reason);
  }

  @override
  Future<bool> retryStart({required String start}) async {
    startCalls.add('retry $start');
    return _setStart(start, {.refused}, .ready);
  }

  @override
  Future<bool> cancelStart({required String start}) async {
    startCalls.add('cancel $start');
    final known = _startOf(start);
    if (known == null || known.state == .canceled) return false;
    return known.thread == null
        ? _removeStart(start)
        : _setStart(start, {known.state}, .canceled);
  }

  @override
  Future<bool> dropStart({required String start}) async {
    startCalls.add('drop $start');
    return _removeStart(start);
  }

  bool _removeStart(String id) {
    if (startsError case final error?) throw error;
    final start = _startOf(id);
    if (start == null) return false;
    startList.remove(start);
    _startsChanged();
    return true;
  }

  @override
  Future<BridgeRan?> acceptStart({required String start}) async {
    startCalls.add('accept $start');
    final known = _startOf(start);
    if (known?.state != .sending) return null;
    startList.remove(known);
    _startsChanged();
    return BridgeRan(
      automation: known!.row!.automation,
      name: known.row!.name,
      notices: const [],
      action: acceptFailure == null ? 'run ${known.id}' : null,
      failure: acceptFailure,
    );
  }

  @override
  Future<bool> acceptMention({required String start}) async {
    startCalls.add('accept $start');
    final known = _startOf(start);
    if (known?.state != .sending) return false;
    startList.remove(known);
    final BridgeStartComment(:page, :comment) = known!.comment!;
    final on = comments[page]!;
    final at = on.indexWhere((kept) => kept.id == comment);
    on[at] = _with(
      on[at],
      asked: [
        ...on[at].asked,
        BridgeWorker(
          host: known.to.host,
          hostName: known.to.hostName,
          thread: known.thread!,
          agent: known.to.agent,
          assignment: known.id,
        ),
      ],
    );
    _startsChanged();
    announce(BridgeResource(kind: .comments, page: page));
    return true;
  }

  @override
  Future<BridgeApplied> mention({
    required String page,
    required String text,
    String? answers,
    required List<BridgeMentioned> agents,
  }) async {
    final id = _id();
    comment(page, text, author: person, id: id, answers: answers);
    ask([
      for (final BridgeMentioned(:host, :hostName, :agent) in agents)
        BridgeStart(
          id: 'ask ${agent.id} $id',
          comment: BridgeStartComment(page: page, comment: id),
          title: 'Page',
          to: BridgeAssign(
            host: host,
            hostName: hostName,
            agent: agent,
            task: '',
          ),
          state: .ready,
        ),
    ]);
    return const BridgeApplied(
      action: 'mention',
      rows: [],
      elements: [],
      ran: [],
    );
  }

  @override
  Future<BridgeTestMessage> testMessage({required String automation}) async =>
      testMessageValue;

  final testedWithoutAgent = <String>[];

  @override
  Future<BridgeRan> testWithoutAgent({required String automation}) async {
    testedWithoutAgent.add(automation);
    return BridgeRan(automation: automation, name: '', notices: const []);
  }

  @override
  Future<BridgeAssignedRow?> rowOfThread({
    required String host,
    required String thread,
  }) async => assignedRows[(host, thread)];

  @override
  Future<BridgeRan> test({required String automation}) async {
    tested.add(automation);
    return _takeRan().firstOrNull ??
        BridgeRan(automation: automation, name: '', notices: const []);
  }

  var agentRoles = <BridgeAgentRole>[
    const BridgeAgentRole(agent: 'liquid-ai', role: canEdit),
  ];

  var agentGrants = <BridgeAgentGrant>[];
  final grantAllowed =
      <({String thread, String role, String? area, int? expires})>[];
  final grantDenied = <String>[];
  final grantRevoked = <String>[];
  var proposals = <BridgeProposal>[];
  final approved = <String>[];
  var workersProposed = const <BridgeWorker>[];

  @override
  Future<List<BridgeWorker>> proposedWorkers({
    required String proposal,
  }) async => workersProposed;

  final proposalDenied = <String>[];

  void _settleProposal(String id) {
    proposals = [
      for (final proposal in proposals)
        if (proposal.id != id) proposal,
    ];
    announce(const BridgeResource(kind: .proposals));
  }

  @override
  Future<String> approve({required String proposal}) async {
    approved.add(proposal);
    _settleProposal(proposal);
    return 'approved';
  }

  @override
  Future<String> deny({required String proposal}) async {
    proposalDenied.add(proposal);
    _settleProposal(proposal);
    return 'denied';
  }

  void _setGrant(
    String host,
    String thread,
    BridgeGrantState state, {
    String? role,
    String? area,
    int? expires,
  }) {
    agentGrants = [
      for (final grant in agentGrants)
        if (grant.host == host && grant.thread == thread)
          BridgeAgentGrant(
            host: host,
            thread: thread,
            profile: grant.profile,
            role: role ?? grant.role,
            area: area,
            expires: expires,
            state: state,
          )
        else
          grant,
    ];
    announce(const BridgeResource(kind: .workspace));
  }

  @override
  Future<String> allowAgentGrant({
    required String host,
    required String thread,
    required String profile,
    required String role,
    String? area,
    PlatformInt64? expires,
  }) async {
    grantAllowed.add((
      thread: thread,
      role: role,
      area: area,
      expires: expires,
    ));
    _setGrant(host, thread, .allowed, role: role, area: area, expires: expires);
    return 'allowed';
  }

  @override
  Future<String> denyAgentGrant({
    required String host,
    required String thread,
  }) async {
    grantDenied.add(thread);
    _setGrant(host, thread, .denied);
    return 'denied';
  }

  @override
  Future<String> revokeAgentGrant({
    required String host,
    required String thread,
  }) async {
    grantRevoked.add(thread);
    _setGrant(host, thread, .revoked);
    return 'revoked';
  }

  final roles = <BridgeRole>[
    _templateRole(canManage, 'Can manage', .canManage, everything),
    _templateRole(
      canEdit,
      'Can edit',
      .canEdit,
      _allowing(comment: true, apply: true),
    ),
    _templateRole(
      canComment,
      'Can comment',
      .canComment,
      _allowing(comment: true),
    ),
    _templateRole(canView, 'Can view', .canView, _allowing()),
  ];
  final allowances = <String, Map<String, BridgeAllows>>{};
  final entries = <BridgeEntry>[];

  final historyAsked = <BridgeEntryQuery>[];
  final changesOf = <String, List<BridgeObjectChange>>{};

  @override
  Future<List<BridgeObjectChange>> entryChanges({
    required List<String> actions,
  }) async => changesOf[actions.first] ?? const [];

  @override
  Future<BridgeHistory> history({required BridgeEntryQuery asked}) async {
    historyAsked.add(asked);
    final start = asked.before == null
        ? 0
        : entries.indexWhere((entry) => entry.actions.last == asked.before) + 1;
    final shown = entries
        .skip(start)
        .where((entry) => asked.page == null || entry.page == asked.page)
        .where((entry) => !asked.agents || entry.actor.kind == .agent)
        .where((entry) => !asked.toReview || entry.toReview)
        .toList();
    return BridgeHistory(
      entries: shown.take(asked.limit.toInt()).toList(),
      more: shown.length > asked.limit.toInt(),
    );
  }

  final pending = <BridgePending>[];
  final reviewMarksOf = <String, BridgeReviewMarks>{};
  final kept = <List<String>>[];

  @override
  Future<List<BridgePending>> toReview() async => .of(pending);

  @override
  Future<BridgeReviewMarks> reviewMarks({required String page}) async =>
      reviewMarksOf[page] ?? const BridgeReviewMarks(created: null, marks: []);

  @override
  Future<void> keep({required List<String> actions}) async {
    kept.add(actions);
    pending.removeWhere((item) => actions.contains(item.action));
    for (final MapEntry(:key, :value) in reviewMarksOf.entries.toList()) {
      reviewMarksOf[key] = BridgeReviewMarks(
        created: actions.contains(value.created) ? null : value.created,
        marks: [
          for (final mark in value.marks)
            if (!actions.contains(mark.action)) mark,
        ],
      );
    }
    _changed(const BridgeResource(kind: .reviews));
  }

  final reverted = <List<String>>[];
  BridgeReverted revertOutcome = const BridgeReverted(
    action: 'reverted',
    conflict: false,
    purged: false,
  );
  Completer<void>? revertGate;

  @override
  Future<BridgeReverted> revert({required List<String> actions}) async {
    reverted.add(actions);
    await revertGate?.future;
    return revertOutcome;
  }

  int undos = 0;
  int redos = 0;
  void Function()? takeBack;

  @override
  Future<bool> undo() async {
    undos++;
    takeBack?.call();
    return true;
  }

  @override
  Future<bool> redo() async {
    redos++;
    return true;
  }

  final versionsOf = <String, List<BridgeVersion>>{};

  @override
  Future<List<BridgeVersion>> versions({required String page}) async =>
      versionsOf[page] ?? const [];

  final comments = <String, List<BridgeComment>>{};

  void comment(
    String page,
    String text, {
    required BridgeActor author,
    String? id,
    String? answers,
    String? host,
    String? thread,
  }) => _comment(
    page,
    text,
    author: author,
    id: id ?? _id(),
    answers: answers,
    host: host,
    thread: thread,
  );

  String rowPageOf(String row) => 'page of $row';

  bool rowWritten(String row) => views[rowPageOf(row)]?.isNotEmpty ?? false;

  final rowVersions = <String, BridgeRowVersion>{};
  final restoredFields = <(String, String)>[];

  @override
  Future<BridgeRowVersion> rowVersion({
    required String page,
    required String to,
  }) async =>
      rowVersions[to] ?? const BridgeRowVersion(text: true, fields: false);

  @override
  Future<void> restoreFields({
    required String page,
    required String to,
  }) async => restoredFields.add((page, to));

  final restored = <(String, String)>[];

  @override
  Future<void> restore({required String page, required String to}) async =>
      restored.add((page, to));

  final purged = <(String?, String?, String?)>[];

  String? heldByLog;

  @override
  Future<String?> purge({
    String? app,
    String? page,
    String? table,
    String? source,
  }) async {
    purged.add((page, table, source));
    return heldByLog;
  }

  final marksAt = <String, BridgeVersionMarks>{};

  @override
  Future<BridgeVersionMarks> versionMarks({
    required String page,
    required String to,
  }) async =>
      marksAt[to] ??
      const BridgeVersionMarks(returning: [], changing: [], leaving: 0);

  final versionAt = <String, FakeWorkspace>{};
  final previewed = <(String, String)>[];

  @override
  Future<LiquidWorkspace> preview({
    required String page,
    required String to,
  }) async {
    previewed.add((page, to));
    await Future<void>.delayed(const Duration(milliseconds: 250));
    return versionAt[to] ?? this;
  }

  Completer<void>? answered;

  BridgeApplied _done({
    String? area,
    String? page,
    String? block,
    String? view,
    String? field,
    String? row,
    String? option,
    String? tab,
    List<String> elements = const [],
    String? line,
    String? automation,
    String? role,
    String? comment,
  }) => BridgeApplied(
    comment: comment,
    action: _id(),
    rows: const [],
    area: area,
    page: page,
    block: block,
    view: view,
    field: field,
    row: row,
    option: option,
    tab: tab,
    elements: elements,
    line: line,
    automation: automation,
    role: role,
    ran: _takeRan(),
  );

  Future<BridgeApplied> _apply(BridgeMutation mutation) async {
    if (gatedKinds?.contains(mutation.kind) ?? true) await gate?.future;
    if (delay case final delay?) await Future<void>.delayed(delay());
    if (refuse case final refused?) throw refused;
    if (refuseKinds.contains(mutation.kind)) throw 'refused';
    if (refuseNext > 0) {
      refuseNext--;
      throw 'refused';
    }
    applied.add(mutation);
    final result =
        _joinedMutation(mutation) ??
        _rolesMutation(mutation) ??
        _commentsMutation(mutation) ??
        _pagesMutation(mutation) ??
        _textMutation(mutation) ??
        _tablesMutation(mutation) ??
        _blocksMutation(mutation)!;
    await ackGate?.future;
    return result;
  }

  final device = <String, String>{};
  final recalled = <String>[];
  bool refuseRemembered = false;

  @override
  Future<String?> remembered({required String key}) async {
    recalled.add(key);
    if (refuseRemembered) throw 'refused';
    return device[key];
  }

  @override
  Future<void> remember({required String key, String? value}) async {
    if (value == null) {
      device.remove(key);
    } else {
      device[key] = value;
    }
  }

  List<String> textsOf(String page) => [
    for (final view in views[page] ?? const <BridgeView>[])
      if (view.kind == .section) ...paragraphsOf(view.block),
  ];

  List<List<String>> sectionsOf(String page) => [
    for (final view in views[page] ?? const <BridgeView>[])
      if (view.kind == .section) shownParagraphsOf(view.block),
  ];

  String addSection(String page, String text, {String? after}) {
    final shown = views.putIfAbsent(page, () => []);
    return _newSection(
      page,
      after == null ? shown.length : shown.indexWhere((v) => v.id == after) + 1,
      text.split('\n'),
    );
  }

  void dropTable(String table) {
    tables.removeWhere((shown) => shown.id == table);
    databases.remove(table);
    _tablesChanged();
    _changed(_tableResource(table));
  }

  void putRows(String page, String block, List<BridgeRow> rows) {
    this.rows[block] = rows;
    _changed(_tableResource(block));
  }

  Completer<void>? agentWorkGate;

  late BridgeIdOffer Function(String table, String? prefix) idOffer =
      (table, prefix) => BridgeIdOffer(
        prefix:
            prefix ??
            databases[table]!.name.toUpperCase().padRight(3).substring(0, 3),
        numbered: false,
        fromColumn: 0,
        newNumbers: rows[table]!.length,
      );

  @override
  Future<BridgeAnswer> query({required BridgeQuery query}) async {
    asked.add(query);
    if (query.kind == .views &&
        viewReadLimit != null &&
        viewReads > viewReadLimit!) {
      throw 'View reads are capped';
    }
    if (query.kind == .agentGrants) await agentWorkGate?.future;
    if (refuseQueries case final refused?) throw refused;
    if (refuseNextQuery == query.kind) {
      refuseNextQuery = null;
      throw 'refused';
    }
    final answer = _answer(query);
    if (deferred case final held? when deferredKinds.contains(query.kind)) {
      final release = Completer<void>();
      held.add(release);
      await release.future;
    }
    return answer;
  }

  @override
  Future<String> addBytes({required List<int> bytes}) async =>
      _attachment(.fromList(bytes));

  @override
  Stream<BridgeUpload> addFile({required String path}) async* {
    final bytes = files[path];
    if (bytes == null) throw '$path: No such file or directory';
    const part = 1 << 20;
    for (var at = part; at < bytes.length; at += part) {
      yield BridgeUpload(written: at, size: bytes.length);
    }
    await uploadGate?.future;
    yield BridgeUpload(
      written: bytes.length,
      size: bytes.length,
      attachment: _attachment(bytes),
    );
  }

  final sourceList = <String, List<BridgeSource>>{};
  final formulaLast = <String, List<BridgeComputed>>{};
  final sourcePaths = <String, String>{};
  final sourceFiles = <(String, String), BridgeSourceFile>{};
  final sourceFolders = <(String, String), List<BridgeFileEntry>>{};
  final located = <(String, String)>[];

  static BridgeSourceFile missingFile = BridgeSourceFile(
    read: .missing,
    name: '',
    path: '',
    size: .zero,
    shown: .other,
    columns: const [],
    rows: const [],
  );

  String? _areaOfSource(String source) {
    for (final MapEntry(:key, :value) in sourceList.entries) {
      if (value.any((known) => known.id == source)) return key;
    }
    return null;
  }

  void _sourcesChanged(String area) =>
      _changed(BridgeResource(kind: .pages, area: area));

  Duration sourcesDelay = .zero;

  @override
  Future<List<BridgeSource>> sources({required String area}) async {
    if (sourcesDelay > .zero) await Future<void>.delayed(sourcesDelay);
    return sourceList[area] ?? const [];
  }

  @override
  Future<String?> sourcePath({required String sourceId}) async =>
      sourcePaths[sourceId];

  final sourceTabList = <String, List<BridgeSourceTab>>{};
  final readThroughs = <String, String?>{};
  final renames = <(String, BridgeSourceRepository)>[];
  final tabUpdates = <(String, String, BridgeSourceTabSetup)>[];

  @override
  Future<void> updateSourceTab({
    required String sourceId,
    required String tabId,
    required String name,
    required BridgeSourceTabSetup tabSetup,
  }) async {
    tabUpdates.add((sourceId, tabId, tabSetup));
    sourceTabList[sourceId] = [
      for (final tab in sourceTabList[sourceId] ?? const <BridgeSourceTab>[])
        if (tab.id == tabId)
          BridgeSourceTab(
            id: tab.id,
            list: tab.list,
            name: name,
            setup: tabSetup,
          )
        else
          tab,
    ];
  }

  @override
  Future<void> removeSourceTab({
    required String sourceId,
    required String tabId,
  }) async {
    sourceTabList[sourceId] = [
      for (final tab in sourceTabList[sourceId] ?? const <BridgeSourceTab>[])
        if (tab.id != tabId) tab,
    ];
  }

  @override
  Future<void> moveSourceTab({
    required String sourceId,
    required String tabId,
    String? after,
  }) async {
    final tabs = [...?sourceTabList[sourceId]];
    final moved = tabs.firstWhere((tab) => tab.id == tabId);
    tabs.remove(moved);
    tabs.insert(
      after == null ? 0 : tabs.indexWhere((tab) => tab.id == after) + 1,
      moved,
    );
    sourceTabList[sourceId] = tabs;
  }

  final repositoryChanges = <(String, BridgeSourceRepository)>[];

  @override
  Future<List<BridgeSourceTab>> sourceTabs({required String sourceId}) async =>
      sourceTabList[sourceId] ?? const [];

  @override
  Future<String?> readThrough({required String sourceId}) async =>
      readThroughs[sourceId];

  @override
  Future<void> followRepositoryRename({
    required String sourceId,
    required BridgeSourceRepository repositoryTo,
  }) async {
    renames.add((sourceId, repositoryTo));
    for (final MapEntry(:key, :value) in sourceList.entries.toList()) {
      sourceList[key] = [
        for (final source in value)
          source.id == sourceId
              ? BridgeSource(
                  id: source.id,
                  parent: source.parent,
                  name: source.name,
                  kind: source.kind,
                  repository: repositoryTo,
                  protected: source.protected,
                  gone: source.gone,
                )
              : source,
      ];
    }
  }

  final addedTabs = <BridgeSourceTab>[];

  @override
  Future<String> addSourceTab({
    required String sourceId,
    String? after,
    required BridgeSourceList list,
    required String name,
    required BridgeSourceTabSetup tabSetup,
  }) async {
    final tab = BridgeSourceTab(
      id: 'added-${addedTabs.length}',
      list: list,
      name: name,
      setup: tabSetup,
    );
    addedTabs.add(tab);
    sourceTabList[sourceId] = [...?sourceTabList[sourceId], tab];
    return tab.id;
  }

  @override
  Future<void> changeRepository({
    required String sourceId,
    required BridgeSourceRepository repositoryTo,
  }) async {
    if (refuseRepositoryChange case final refused?) throw refused;
    repositoryChanges.add((sourceId, repositoryTo));
  }

  Object? refuseRepositoryChange;

  final imported = <List<String>>[];

  @override
  Future<String> importMarkdown({
    required String area,
    String? parent,
    required List<String> paths,
  }) async {
    imported.add(paths);
    String? first;
    for (final path in paths) {
      final title = path.split('/').last.replaceAll('.md', '');
      final applied = await apply(
        mutation: mutation(
          .createPage,
          area: area,
          parent: parent,
          text: title,
        ),
      );
      first ??= applied.page;
      addSection(applied.page!, 'From $title');
    }
    return first!;
  }

  @override
  Future<String> markdownOfViews({
    required String page,
    required String first,
    required String last,
  }) async {
    final shown = views[page]!;
    final from = shown.indexWhere((view) => view.id == first);
    final to = shown.indexWhere((view) => view.id == last);
    return [
      for (final view in shown.sublist(from, to + 1))
        if (view.kind == .section) ...paragraphsOf(view.block),
    ].join('\n\n');
  }

  @override
  Future<BridgeExport> exportMarkdown({
    required String page,
    required bool subpages,
  }) async {
    final title = [for (final tree in pages.values) ...tree]
        .firstWhere((shown) => shown.id == page)
        .title;
    return BridgeExport(
      files: [
        BridgeMarkdownFile(
          path: '$title.md',
          text: '# $title\n\n${textsOf(page).join('\n\n')}\n',
        ),
        if (subpages)
          BridgeMarkdownFile(path: '$title/Child.md', text: '# Child\n'),
      ],
      leftOut: [
        for (final view in views[page] ?? const <BridgeView>[])
          if (view.kind == .whiteboard)
            BridgeLeftOut(kind: view.kind, name: view.title),
      ],
    );
  }

  final repositoryAdds = <List<BridgeSourceRepository>>[];

  @override
  Future<List<String>> addRepositories({
    required String area,
    String? parent,
    required List<BridgeSourceRepository> repositories,
  }) async {
    repositoryAdds.add(repositories);
    final ids = [for (final _ in repositories) _id()];
    sourceList[area] = [
      ...?sourceList[area],
      for (final (index, repository) in repositories.indexed)
        BridgeSource(
          id: ids[index],
          parent: parent,
          name: repository.name,
          kind: .repository,
          repository: repository,
          protected: false,
          gone: false,
        ),
    ];
    _sourcesChanged(area);
    return ids;
  }

  @override
  Future<void> setReadThrough({required String sourceId, String? host}) async {
    if (host == null) {
      readThroughs.remove(sourceId);
    } else {
      readThroughs[sourceId] = host;
    }
  }

  @override
  Future<String> addSource({
    required String area,
    String? parent,
    required String path,
  }) async {
    final id = _id();
    final folder = sourceFolders.containsKey((path, ''));
    sourceList[area] = [
      ...?sourceList[area],
      BridgeSource(
        id: id,
        parent: parent,
        name: path.split('/').last,
        kind: folder ? .folder : .file,
        protected: false,
        gone: false,
      ),
    ];
    sourcePaths[id] = path;
    if (sourceFiles[(path, '')] case final file?) sourceFiles[(id, '')] = file;
    for (final MapEntry(:key, :value) in [...sourceFolders.entries]) {
      if (key.$1 == path) sourceFolders[(id, key.$2)] = value;
    }
    for (final MapEntry(:key, :value) in [...sourceFiles.entries]) {
      if (key.$1 == path) sourceFiles[(id, key.$2)] = value;
    }
    _sourcesChanged(area);
    return id;
  }

  @override
  Future<void> renameSource({
    required String sourceId,
    required String name,
  }) async {
    final area = _areaOfSource(sourceId)!;
    sourceList[area] = [
      for (final known in sourceList[area]!)
        known.id == sourceId
            ? BridgeSource(
                id: known.id,
                parent: known.parent,
                name: name,
                kind: known.kind,
                protected: known.protected,
                gone: known.gone,
              )
            : known,
    ];
    _sourcesChanged(area);
  }

  @override
  Future<void> removeSource({required String sourceId}) async {
    final area = _areaOfSource(sourceId)!;
    sourceList[area] = [
      for (final known in sourceList[area]!)
        if (known.id != sourceId) known,
    ];
    _sourcesChanged(area);
  }

  @override
  Future<void> moveSource({
    required String sourceId,
    String? parent,
    String? after,
  }) async {
    final area = _areaOfSource(sourceId)!;
    final listed = [...sourceList[area]!];
    final moved = listed.firstWhere((known) => known.id == sourceId);
    listed.remove(moved);
    final placed = BridgeSource(
      id: moved.id,
      parent: parent,
      name: moved.name,
      kind: moved.kind,
      protected: moved.protected,
      gone: moved.gone,
    );
    if (after == null) {
      listed.add(placed);
    } else {
      listed.insert(
        listed.indexWhere((known) => known.id == after) + 1,
        placed,
      );
    }
    sourceList[area] = listed;
    _sourcesChanged(area);
  }

  @override
  Future<void> locateSource({
    required String sourceId,
    required String path,
  }) async {
    located.add((sourceId, path));
    sourcePaths[sourceId] = path;
  }

  @override
  Future<BridgeFolder> sourceFolder({
    required String sourceId,
    required String inside,
  }) async => switch (sourceFolders[(sourceId, inside)]) {
    final entries? => BridgeFolder(read: .read, entries: entries),
    null => const BridgeFolder(read: .missing, entries: []),
  };

  @override
  Future<BridgeSourceFile> sourceFile({
    required String sourceId,
    required String inside,
  }) async => sourceFiles[(sourceId, inside)] ?? missingFile;

  @override
  Future<List<BridgeSourceUser>> sourceUsers({
    required String sourceId,
  }) async => const [];

  final attachmentReads = <String>[];

  @override
  Future<Uint8List> readAttachment({required String attachment}) async {
    attachmentReads.add(attachment);
    return attachments[attachment] ?? (throw 'not found');
  }

  @override
  Future<Uint8List> readAttachmentRange({
    required String attachment,
    required int start,
    required int length,
  }) async {
    attachmentReads.add(attachment);
    final bytes = attachments[attachment] ?? (throw 'not found');
    return .sublistView(bytes, start, start + length);
  }

  @override
  Future<void> saveAttachment({
    required String attachment,
    required String path,
  }) async => saved[path] = attachments[attachment] ?? (throw 'not found');

  @override
  Stream<BridgeChange> subscribe({
    required int subscription,
    required BridgeResource resource,
  }) {
    _live();
    final controller = StreamController<BridgeChange>();
    _followers[subscription] = (resource, controller);
    controller.add(
      BridgeChange(resource: resource, seq: _seqs[_treeOf(resource)] ?? 0),
    );
    return controller.stream;
  }

  @override
  Future<void> close({required int subscription}) async {
    _live();
    await _followers.remove(subscription)?.$2.close();
  }

  void _live() {
    if (isDisposed) throw StateError('RustArc used after disposed');
  }

  void announce(BridgeResource resource) => _changed(resource);

  void _changed(BridgeResource resource) {
    final tree = _treeOf(resource);
    final seq = _seqs[tree] = (_seqs[tree] ?? 0) + 1;
    for (final (followed, controller) in _followers.values) {
      if (followed == tree) {
        controller.add(BridgeChange(resource: resource, seq: seq));
      }
    }
  }

  BridgeResource _treeOf(BridgeResource resource) => resource.kind == .pages
      ? BridgeResource(kind: resource.kind, area: resource.area)
      : resource;

  final appSources = <String, (String, Map<String, String>)>{};
  bool appViewsAnswer = true;
  final appViews = <int, StreamController<BridgeAppView>>{};
  final openedViews = <(String, String)>[];
  final appEvents = <(int, int, String)>[];
  final appConfirms = <(int, int)>[];

  @override
  Stream<BridgeAppView> openAppView({
    required int view,
    required String page,
    required String block,
    String? role,
  }) {
    _live();
    final controller = StreamController<BridgeAppView>();
    appViews[view] = controller;
    openedViews.add((page, block));
    if (appViewsAnswer) {
      controller.add(appTree({'type': 'Stack', 'props': {}, 'children': []}));
    }
    return controller.stream;
  }

  @override
  Future<void> sendAppEvent({
    required int view,
    required int handlerId,
    required String value,
  }) async => appEvents.add((view, handlerId, value));

  @override
  Future<void> confirmAppView({
    required int view,
    required int applied,
  }) async => appConfirms.add((view, applied));

  @override
  Future<void> closeAppView({required int view}) async {
    await appViews.remove(view)?.close();
  }

  List<String> drops = const [];

  @override
  Future<List<String>> appDrops({
    required String page,
    required String block,
    int? version,
  }) async => drops;

  @override
  Future<String> appFiles({required String page, required String block}) async {
    final (entry, files) = appSources[block] ?? (throw 'no App $block');
    return jsonEncode({'entry': entry, 'files': files});
  }

  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

BridgeAppView appTree(Object tree) =>
    BridgeAppView(kind: .tree, text: jsonEncode(tree));

BridgeAppView appCrashed(String message) =>
    BridgeAppView(kind: .crashed, text: message);
