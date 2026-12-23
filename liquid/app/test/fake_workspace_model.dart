part of 'fake_workspace.dart';

BridgeLocalModel localModelAt(
  BridgeModelStage stage, {
  int loaded = 0,
  int? secondsLeft,
  int needs = 0,
  int has = 0,
  int? update,
}) => BridgeLocalModel(
  name: 'Small-4B',
  maker: 'Example',
  license: 'Apache 2.0',
  licenseUrl: 'https://example.com/license',
  source: 'example.com',
  bytes: 3000000000,
  memory: 4 << 30,
  update: update,
  millisPerRow: stage == .ready ? 1000 : null,
  stage: stage,
  loaded: loaded,
  total: 3000000000,
  secondsLeft: secondsLeft,
  needs: needs,
  has: has,
);

mixin _FakeModel implements LiquidWorkspace {
  void announce(BridgeResource resource);

  BridgeLocalModel? model;
  final askList = <BridgeWaiting>[];
  final openList = <BridgeOpenRow>[];
  final heldList = <String, List<BridgeHeldRow>>{};
  final modelCalls = <String>[];
  final turns = <BridgeModelTurn>[];
  Completer<void>? modelGate;
  var working = 0;
  var closing = false;
  List<String> sortedRows = const [];
  List<BridgeTrialCount> trialCounts = const [];
  BridgeFill? tried;

  void setModel(BridgeLocalModel? next) {
    model = next;
    announce(const BridgeResource(kind: .localModel));
  }

  void setAsks(List<BridgeWaiting> asks) {
    askList
      ..clear()
      ..addAll(asks);
    announce(const BridgeResource(kind: .asks));
  }

  void setOpen(List<BridgeOpenRow> rows) {
    openList
      ..clear()
      ..addAll(rows);
    announce(const BridgeResource(kind: .asks));
  }

  @override
  Future<BridgeLocalModel?> localModel() async => model;

  @override
  Future<List<BridgeWaiting>> asks() async => [...askList];

  var waitingAsked = 0;

  Map<String, List<BridgeRow>> get rows;

  @override
  Future<List<BridgeRowsWaiting>> rowsWaiting({required String table}) async {
    waitingAsked++;
    final found = <String, int>{};
    for (final row in rows[table] ?? const <BridgeRow>[]) {
      for (final computer in {
        for (final mark in row.marks)
          if (mark.state == .waits && !mark.here) mark.computer ?? '',
      }) {
        found[computer] = (found[computer] ?? 0) + 1;
      }
    }
    return [
      for (final MapEntry(key: computer, value: rows) in found.entries)
        BridgeRowsWaiting(computer: computer, rows: rows),
    ];
  }

  @override
  Future<List<BridgeOpenRow>> openRows() async => [...openList];

  @override
  Future<List<BridgeHeldRow>> heldRows({required String table}) async =>
      heldList[table] ?? const [];

  @override
  Future<void> loadModel() async => modelCalls.add('load');

  @override
  Future<void> pauseModel() async => modelCalls.add('pause');

  @override
  Future<void> removeModel() async => modelCalls.add('remove');

  @override
  Future<void> closeModel() async {
    modelCalls.add('close');
    closing = true;
  }

  @override
  Future<void> cancelModel() async => modelCalls.add('cancel');

  @override
  Future<void> confirmAsks({
    required List<String> confirmed,
    required List<String> declined,
  }) async {
    if (confirmed.isNotEmpty) modelCalls.add('confirm ${confirmed.length}');
    if (declined.isNotEmpty) modelCalls.add('decline ${declined.length}');
    setAsks([
      for (final ask in askList)
        if (!declined.contains(ask.id))
          BridgeWaiting(
            id: ask.id,
            automation: ask.automation,
            name: ask.name,
            table: ask.table,
            row: ask.row,
            title: ask.title,
            confirmed: ask.confirmed || confirmed.contains(ask.id),
            failed: confirmed.contains(ask.id) ? null : ask.failed,
          ),
    ]);
  }

  @override
  Future<int> fillEmptyRows({required String automation}) async {
    modelCalls.add('fill $automation');
    return 0;
  }

  @override
  Future<bool> startOutside({required String start}) async {
    modelCalls.add('start $start');
    return true;
  }

  @override
  Future<BridgeModelTurn> workOnNext() async {
    if (model?.stage != .ready) {
      return const BridgeModelTurn(kind: .idle, ran: []);
    }
    working++;
    await modelGate?.future;
    working--;
    if (closing) return const BridgeModelTurn(kind: .canceled, ran: []);
    if (turns.isNotEmpty) return turns.removeAt(0);
    final next = askList
        .where((ask) => ask.confirmed && ask.failed == null)
        .firstOrNull;
    if (next == null) return const BridgeModelTurn(kind: .idle, ran: []);
    askList.remove(next);
    announce(const BridgeResource(kind: .asks));
    return const BridgeModelTurn(kind: .done, ran: []);
  }

  @override
  Future<List<String>> trialRows({
    required String table,
    required BridgeFill fill,
  }) async => sortedRows;

  @override
  Future<BridgeTried> tryRow({
    required String table,
    required String row,
    required BridgeFill fill,
  }) async {
    tried = fill;
    modelCalls.add('try $row');
    await modelGate?.future;
    return BridgeTried(kind: .done, counts: trialCounts);
  }
}
