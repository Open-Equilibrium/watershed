import 'dart:async';
import 'dart:io';
import 'dart:math';
import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/automation.dart';
import 'package:liquid/src/rust/api/calculation.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/rust/api/history.dart';
import 'package:liquid/src/rust/api/joined.dart';
import 'package:liquid/src/rust/api/replica.dart';
import 'package:liquid/src/rust/api/section.dart';
import 'package:liquid/src/rust/api/source.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/rust/third_party/liquid_core.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'core_library.dart';
import 'focus_kit.dart';

const canManage = '00000000000000000000000000000001';
const canEdit = '00000000000000000000000000000002';
const canView = '00000000000000000000000000000003';
const canSuggest = '00000000000000000000000000000005';

const _appUi = """
export default function View() {
  return <p>Ready</p>;
}
""";

String _appCode(List<AppAction> actions, List<String> connections) =>
    """
import { action, app, connection } from "liquid:app";

export default app({
  connections: { ${connections.map((alias) => '$alias: connection()').join(', ')} },
  actions: {
${[for (final AppAction(:name, :description) in actions) '    $name: action({ description: "$description", args: {} }, () => {}),'].join('\n')}
  },
});
""";

class CoreWorkspace({var Map<String, Object?>? model}) implements CoreCalls {
  this {
    CoreLibrary.instance.startClock();
    final dir = Directory('${_folder.path}/workspace')..createSync();
    File('${dir.path}/replica.keyname').writeAsStringSync('0a' * 16);
    open();
    addTearDown(dispose);
  }

  final _folder = Directory.systemTemp.createTempSync('liquid-core-');
  final _key = Uint8List.fromList([
    for (var at = 0; at < 32; at++) Random().nextInt(256),
  ]);

  late LiquidWorkspace bridge;

  void open() => bridge = CoreLibrary.instance.open(
    '${_folder.path}/workspace',
    _key,
    calls: this,
    model: model,
  );

  void reopen() {
    if (!bridge.isDisposed) bridge.dispose();
    open();
  }

  void allowAgent({
    String role = canEdit,
    String thread = 'thread-1',
    String host = 'desk',
    String? profile,
  }) => now(
    (bridge) => bridge.allowAgentGrant(
      host: host,
      thread: thread,
      profile: profile ?? bridge.builtInAgent(),
      role: role,
    ),
  );

  String path(String name) => '${_folder.path}/files/$name';

  String file(String name, [List<int> bytes = const []]) =>
      (File(path(name))
            ..createSync(recursive: true)
            ..writeAsBytesSync(bytes))
          .path;

  void pass(Duration time) => CoreLibrary.instance.pass(time);

  bool _over = false;

  void Function()? forgets;

  void dispose() {
    _over = true;
    if (!bridge.isDisposed) bridge.dispose();
    _folder.deleteSync(recursive: true);
  }

  String addSource(String name, [List<int> bytes = const []]) => now(
    (bridge) =>
        bridge.addSource(area: areas.single.id, path: file(name, bytes)),
  );

  String addRepository(String area, BridgeSourceRepository repository) => now(
    (bridge) => bridge.addRepositories(area: area, repositories: [repository]),
  ).single;

  String? readThroughOf(String source) =>
      now((bridge) => bridge.readThrough(sourceId: source));

  T now<T>(Future<T> Function(LiquidWorkspace bridge) ask) =>
      CoreLibrary.instance.now(() => ask(bridge));

  String? person(Map<String, Object?> mutation) {
    final done = CoreLibrary.instance.ask(bridge, {'person': mutation}) as Map;
    return done['row'] as String?;
  }

  BridgeWorkspaceAutomation automation(String id) =>
      ask(.automations).automations.singleWhere((kept) => kept.id == id);

  void switchTo(String id, {required bool on}) => now(
    (bridge) => bridge.apply(
      mutation: mutation(
        .setAutomationOn,
        automation: id,
        on: on,
        named: [automation(id).mark],
      ),
    ),
  );

  void beginWeeks(int daysAfterMonday) =>
      CoreLibrary.instance.ask(bridge, {'week': daysAfterMonday});

  void tellModel(Map<String, Object?> told) =>
      CoreLibrary.instance.ask(bridge, {'model': told});

  String receive(String table, Map<String, Object?> cells) {
    final got = CoreLibrary.instance.ask(bridge, {
      'outside': [
        table,
        [
          for (final MapEntry(:key, :value) in cells.entries) [key, value],
        ],
      ],
    });
    return (got! as Map)['row'] as String;
  }

  String addApp(
    String page,
    String name, {
    String? after,
    List<AppAction> actions = const [],
    List<String> connections = const [],
    String? code,
    String? ui,
  }) {
    person({
      'CreateApp': {
        'page': page,
        'after': after,
        'name': name,
        'entry': 'app.ts',
        'files': {
          'app.ts': code ?? _appCode(actions, connections),
          'ui.tsx': ui ?? _appUi,
        },
      },
    });
    final views = viewsOf(page);
    return views[after == null
            ? 0
            : views.indexWhere((view) => view.id == after) + 1]
        .id;
  }

  Object? agent(
    String command,
    Map<String, Object?> args, {
    String thread = 'thread-1',
    String host = 'desk',
    String? profile,
    String? over,
    String? run,
  }) => CoreLibrary.instance.ask(bridge, {
    'host': host,
    'run': ?run,
    'profile': ?profile,
    'over': ?over,
    'agent': {'thread': thread, 'command': command, 'args': args},
  });

  bool link(
    String host, {
    String? liq = '/usr/local/bin/liq',
    String name = 'Build server',
    String? over,
  }) => CoreLibrary.instance.ask(bridge, {
    'links': {
      'host': host,
      'over': over ?? 'link of $host',
      'name': name,
      'liq': ?liq,
    },
  }) as bool;

  void unlink(String host) => unlinkOver('link of $host');

  void unlinkOver(String link) =>
      CoreLibrary.instance.ask(bridge, {'unlinks': link});

  void isHere(String host) => CoreLibrary.instance.ask(bridge, {'local': host});

  void onHost(String host) => CoreLibrary.instance.ask(bridge, {'here': host});

  void showWithoutTable(String page, String view) =>
      CoreLibrary.instance.ask(bridge, {
        'without_table': [page, view],
      });

  String? remembered(String key) =>
      now((bridge) => bridge.remembered(key: key));

  String draftOf(String page, String block) =>
      ask(.app, page: page, block: block).app!.draft!.content;

  BridgeAnswer ask(
    BridgeQueryKind kind, {
    String? area,
    String? page,
    String? block,
    String? row,
  }) => now(
    (bridge) => bridge.query(
      query: query(kind, area: area, page: page, block: block, row: row),
    ),
  );

  List<BridgeArea> get areas => ask(.areas).areas;

  List<BridgeTable> get tables => ask(.tables).tables;

  Future<void> shows(WidgetTester tester, Finder shown) async {
    await answer(tester, 'What the App shows', () {
      CoreLibrary.instance.deliver();
      return shown.evaluate().isNotEmpty;
    });
    await tester.pumpAndSettle();
    expect(shown, findsWidgets);
  }

  List<AppEntry> get apps => ask(.apps).apps;

  List<BridgePage> pagesOf(String area) => ask(.pages, area: area).pages;

  String get name => ask(.workspace).text!;

  BridgeDatabase database(String table) =>
      ask(.database, block: table).database!;

  List<BridgeRow> rowsOf(String table) => ask(.rows, block: table).rows;

  List<BridgeAgentGrant> get grants => ask(.agentGrants).agentGrants;

  List<BridgeSource> sourcesOf(String area) =>
      now((bridge) => bridge.sources(area: area));

  List<BridgeView> viewsOf(String page) => ask(.views, page: page).views;

  List<BridgeEntry> entries({String? page, int limit = 50}) => now(
    (bridge) => bridge.history(
      asked: BridgeEntryQuery(
        page: page,
        limit: limit,
        agents: false,
        mine: false,
        toReview: false,
      ),
    ),
  ).entries;

  List<String> paragraphsOf(String page, String block) => [
    for (final paragraph in ask(.section, page: page, block: block).section)
      paragraph.runs.map(_shown).join(),
  ];

  List<List<String>> sectionsOf(String page) => [
    for (final view in viewsOf(page))
      if (view.kind == .section) paragraphsOf(page, view.block),
  ];

  List<String> textsOf(String page) =>
      sectionsOf(page).expand((paragraphs) => paragraphs).toList();

  static String _shown(BridgeRun run) =>
      run.marks.where((mark) => mark.kind == .value).firstOrNull?.shown ??
      run.text;

  final applied = <BridgeMutation>[];
  final asked = <BridgeQuery>[];
  final calls = <({String name, Map<String, dynamic> args})>[];

  Iterable<Map<String, dynamic>> called(String name) =>
      calls.where((call) => call.name == name).map((call) => call.args);

  List<BridgeResource> get followed {
    final closed = {for (final call in called('close')) call['subscription']};
    return [
      for (final call in called('subscribe'))
        if (!closed.contains(call['subscription']))
          call['resource'] as BridgeResource,
    ];
  }

  Completer<void>? gate;
  Set<BridgeMutationKind>? gatedKinds;
  Completer<void>? ackGate;
  final holds = <String, Completer<void>>{};
  final failures = <String, String>{};
  final answers = <String, Object?>{};
  final unknown = <String, String?>{};
  final otherIds = <String, BridgeCell>{};
  final elsewhere = <String, String>{};
  bool closedTables = false;

  String? unsaved;
  @override
  Completer<void>? uploadGate;
  String? refuse;
  Set<BridgeMutationKind> refuseKinds = {};
  int refuseNext = 0;
  String? refuseQueries;
  BridgeQueryKind? refuseNextQuery;
  List<Completer<void>>? deferred;
  Set<BridgeQueryKind> deferredKinds = {};

  void deferReads(BridgeQueryKind kind) {
    deferredKinds = {kind};
    deferred = [];
  }

  void resumeReads() {
    deferredKinds = {};
    for (final read in [...?deferred]) {
      if (!read.isCompleted) read.complete();
    }
  }

  @override
  void begins(String name, Map<String, dynamic> args) =>
      calls.add((name: name.replaceFirst('LiquidWorkspace_', ''), args: args));

  @override
  Future<T> through<T>(
    String name,
    Map<String, dynamic> args,
    T Function() run,
  ) => switch (name) {
    _ when _over => Completer<T>().future,
    'LiquidWorkspace_apply' => _apply(args['mutation'], run),
    'LiquidWorkspace_query' => _query(args['query'], run),
    'LiquidWorkspace_unlink_forgotten_hosts' => _unlinksNone(),
    _ => _call(name.replaceFirst('LiquidWorkspace_', ''), args, run),
  };

  Future<T> _unlinksNone<T>() async {
    calls.add((name: 'unlink_forgotten_hosts', args: const {}));
    forgets?.call();
    return null as T;
  }

  Future<T> _call<T>(
    String name,
    Map<String, dynamic> args,
    T Function() run,
  ) async {
    calls.add((name: name, args: args));
    if (holds[name] case final hold?) await hold.future;
    if (args['preview'] == false) await holds['$name:write']?.future;
    if (failures[name] case final failure?) throw failure;
    final answer = run();
    return answers.containsKey(name) ? answers[name] as T : answer;
  }

  Future<T> _apply<T>(BridgeMutation mutation, T Function() run) async {
    if (gate case final gate?
        when gatedKinds?.contains(mutation.kind) ?? true) {
      await gate.future;
    }
    if (refuse case final refused?) throw refused;
    if (refuseKinds.contains(mutation.kind)) throw 'refused';
    if (refuseNext > 0) {
      refuseNext--;
      throw 'refused';
    }
    applied.add(mutation);
    final answer = run();
    await ackGate?.future;
    return answer;
  }

  Future<T> _query<T>(BridgeQuery query, T Function() run) async {
    asked.add(query);
    if (refuseQueries case final refused?) throw refused;
    if (refuseNextQuery == query.kind) {
      refuseNextQuery = null;
      throw 'refused';
    }
    final answer = run();
    if (answer case BridgeAnswer(:final views) when unknown.isNotEmpty) {
      for (final (at, view) in views.indexed) {
        if (unknown.containsKey(view.id)) {
          views[at] = BridgeView(
            id: view.id,
            block: view.block,
            title: '',
            kind: .unknown,
            kindName: unknown[view.id],
            tabs: const [],
          );
        }
      }
    }
    if (answer case BridgeAnswer(:final rows) when otherIds.isNotEmpty) {
      for (final BridgeRow(:id, :cells) in rows) {
        final at = cells.indexWhere((cell) => cell.value.kind == .id);
        if (otherIds[id] case final other? when at >= 0) {
          cells[at] = BridgeFieldCell(field: cells[at].field, value: other);
        }
      }
    }
    if (answer case BridgeAnswer(:final rows) when elsewhere.isNotEmpty) {
      for (final BridgeRow(:id, :marks) in rows) {
        if (elsewhere[id] case final computer?) {
          marks.setAll(0, [for (final mark in marks) _markAt(mark, computer)]);
        }
      }
    }
    if (deferredKinds.contains(query.kind)) {
      final release = Completer<void>();
      deferred!.add(release);
      await release.future;
    }
    if (answer
        case BridgeAnswer(
          joined: BridgeJoinedTables(:final tables, :final columns),
        )
        when closedTables) {
      return _Joined(
        BridgeJoinedTables(tables: tables, columns: columns, incomplete: true),
      ) as T;
    }
    if (answer case BridgeAnswer(:final text, :final icon)
        when query.kind == .workspace && unsaved != null) {
      final why = unsaved;
      unsaved = null;
      return _Unsaved(text, icon, why) as T;
    }
    return answer;
  }
}

BridgeAiMark _markAt(BridgeAiMark mark, String computer) => BridgeAiMark(
  id: mark.id,
  field: mark.field,
  at: mark.at,
  automation: mark.automation,
  state: mark.state,
  computer: computer,
  here: false,
  chances: mark.chances,
);

abstract class _Answer() extends Fake implements BridgeAnswer {
  @override
  int get revision => 0;
  @override
  List<BridgePage> get pages => const [];
  @override
  List<BridgeTable> get tables => const [];
  @override
  List<BridgeView> get views => const [];
  @override
  List<BridgeLine> get lines => const [];
  @override
  BridgeDatabase? get database => null;
  @override
  List<BridgeRow> get rows => const [];
  @override
  List<BridgeGroup> get groups => const [];
  @override
  List<BridgeSubGroup> get subs => const [];
}

class _Unsaved(
  @override final String? text,
  @override final String? icon,
  @override final String? unsaved,
) extends _Answer;

class _Joined(@override final BridgeJoinedTables joined) extends _Answer;
