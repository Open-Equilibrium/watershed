import 'dart:async';
import 'dart:convert';

import 'package:flutter/foundation.dart';

import '../rust/api/automation.dart';
import '../rust/api/local_model.dart';
import '../rust/third_party/liquid_core.dart';
import 'same_content.dart';
import 'table_view_parts.dart' show touchFirst;
import 'workspace_state.dart';

String get thisComputer =>
    defaultTargetPlatform == .macOS ? 'this Mac' : 'this computer';

String gigabytes(int bytes) => '${(bytes / 1e9).toStringAsFixed(1)} GB';

String memoryOf(int bytes) => '${(bytes / (1 << 30)).round()} GB';

String loadedOf(BridgeLocalModel model) =>
    '${(model.loaded / 1e9).toStringAsFixed(1)} of ${gigabytes(model.total)}';

String downloadMeans(BridgeLocalModel model) =>
    'Downloads ${gigabytes(model.bytes)} once and needs about '
    '${memoryOf(model.memory)} of memory while it works. It suggests values '
    'and can be wrong. It sends your rows nowhere.';

BridgeFill? fillOf(BridgeAutomationSetup setup) =>
    setup.steps.map((step) => step.fill).nonNulls.firstOrNull;

bool mayPassOutside(List<BridgeStep> steps) =>
    steps.any((step) => step.fill != null) &&
    steps.any((step) => step.assign != null);

extension ModelStages on BridgeLocalModel {
  bool get fits => stage != .tooLittleMemory && stage != .noGraphics;

  bool get ready => stage == .ready;

  bool get onItsWay => switch (stage) {
    .loading || .paused || .interrupted || .checking => true,
    _ => false,
  };
}

extension WaitingStages on BridgeWaiting {
  bool get goesOn => confirmed && failed == null;
}

typedef FillProgress = ({String automation, int done, int total});

class ManyFills(
  final List<BridgeWaiting> rows,
  final void Function(int count) answer,
);

class LocalModelState(final WorkspaceState _state) extends ChangeNotifier {
  static const askAbove = 5;
  static const burst = Duration(milliseconds: 300);
  static const _stopsInARow = 10;

  final asking = ValueNotifier<ManyFills?>(null);
  late final offers = ModelOffers(_state, this);

  BridgeLocalModel? _model;
  List<BridgeWaiting> _waiting = const [];
  List<OpenRow> _open = const [];
  final _counted = <String, ({int done, int total})>{};
  final _settling = <String>{};
  final _unsaved = <String>{};
  Timer? _collect;
  var _stops = 0;
  Future<void>? _work;
  var _again = false;
  var _closing = false;
  var _disposed = false;

  BridgeLocalModel? get model => _model;

  List<BridgeWaiting> get waiting => _waiting;

  bool get keepsStopping => _stops >= _stopsInARow;

  bool get works => (_model?.ready ?? false) && !keepsStopping;

  List<BridgeWorkspaceAutomation> get users => [
    for (final automation in _state.automations.value)
      if (automation.on_ && fillOf(automation.setup) != null) automation,
  ];

  @override
  void dispose() {
    _disposed = true;
    _collect?.cancel();
    asking.dispose();
    offers.dispose();
    super.dispose();
  }

  Future<void> close() async {
    _closing = true;
    _collect?.cancel();
    final work = _work;
    if (_model != null) {
      try {
        await _state.workspace.closeModel();
      } on Object catch (error) {
        _state.report('Liquid could not stop the local model: $error');
      }
    }
    await work;
  }

  Future<void> readModel() async {
    final read = await _state.workspace.localModel();
    if (_disposed) return;
    if (!(_model?.ready ?? false) && (read?.ready ?? false)) _stops = 0;
    _model = read;
    notifyListeners();
    _goOn();
  }

  Future<void> readAsks() async {
    final waiting = await _state.workspace.asks();
    final open = await _state.workspace.openRows();
    if (_disposed) return;
    _count(waiting);
    _waiting = waiting;
    _open = open;
    final ids = {for (final row in _unconfirmed) row.id};
    _settling.retainAll(ids);
    _unsaved.retainAll(ids);
    if (ids.length > _settling.length) {
      _collect?.cancel();
      _collect = Timer(burst, _confirm);
    }
    notifyListeners();
    _goOn();
  }

  Iterable<BridgeWaiting> get _unconfirmed =>
      _waiting.where((row) => !row.confirmed);

  void _count(List<BridgeWaiting> waiting) {
    final before = {
      for (final row in _waiting)
        if (row.goesOn) row.id,
    };
    final now = <String, Set<String>>{};
    for (final row in waiting) {
      if (row.goesOn) (now[row.automation] ??= {}).add(row.id);
    }
    _counted.removeWhere((automation, _) => !now.containsKey(automation));
    now.forEach((automation, ids) {
      final kept = _counted[automation] ?? (done: 0, total: 0);
      final left = kept.total - kept.done;
      final added = ids.difference(before).length;
      _counted[automation] = (
        done: kept.done + left + added - ids.length,
        total: kept.total + added,
      );
    });
  }

  FillProgress? progressOn(String table) {
    for (final row in _waiting) {
      if (!row.goesOn || row.table != table) continue;
      if (_counted[row.automation] case (:final done, :final total)) {
        return (automation: row.automation, done: done, total: total);
      }
    }
    return null;
  }

  List<BridgeWaiting> failedOn(String table) => [
    for (final row in _waiting)
      if (row.table == table && row.failed != null) row,
  ];

  Future<void> retry(List<BridgeWaiting> rows) {
    _stops = 0;
    return _settled([for (final row in rows) row.id], const []);
  }

  int openOn(String table) => {
    for (final open in _open)
      if (open.table == table) open.row,
  }.length;

  List<String> needsOf(String table, String row) => [
    for (final open in _open)
      if (open.table == table && open.row == row) ...open.needs,
  ];

  void _confirm() {
    if (_closing || _disposed || asking.value != null) return;
    final groups = <String, List<BridgeWaiting>>{};
    for (final row in _unconfirmed) {
      if (!_settling.contains(row.id)) (groups[row.automation] ??= []).add(row);
    }
    final few = <BridgeWaiting>[];
    for (final rows in groups.values) {
      if (rows.length > askAbove ||
          rows.any((row) => _unsaved.contains(row.id))) {
        asking.value ??= ManyFills(rows, (count) => _answered(rows, count));
      } else {
        few.addAll(rows);
      }
    }
    _settle(few, const []);
  }

  void _answered(List<BridgeWaiting> rows, int count) {
    asking.value = null;
    _settle(rows.take(count), rows.skip(count));
    _confirm();
  }

  void _settle(
    Iterable<BridgeWaiting> confirmed,
    Iterable<BridgeWaiting> declined,
  ) {
    final yes = [for (final row in confirmed) row.id];
    final no = [for (final row in declined) row.id];
    if (yes.isEmpty && no.isEmpty) return;
    _settling.addAll([...yes, ...no]);
    unawaited(_settled(yes, no));
  }

  Future<void> _settled(List<String> confirmed, List<String> declined) async {
    try {
      await _state.workspace.confirmAsks(
        confirmed: confirmed,
        declined: declined,
      );
    } on Object catch (error) {
      if (_disposed) return;
      final ids = [...confirmed, ...declined];
      _settling.removeAll(ids);
      if (declined.isNotEmpty) _unsaved.addAll(ids);
      _state.report('Liquid did not save this: $error');
    }
  }

  void _goOn() {
    _again = true;
    if (_work != null || _closing || _disposed || keepsStopping) return;
    if (_waiting.isEmpty && !(_model?.ready ?? false)) return;
    unawaited(_work = _loop().whenComplete(() => _work = null));
  }

  Future<void> _loop() async {
    while (!_closing && !_disposed && !keepsStopping) {
      _again = false;
      final BridgeModelTurn turn;
      try {
        turn = await _state.workspace.workOnNext();
      } on Object catch (error) {
        if (!_disposed) {
          _state.report('Liquid could not fill in the next row: $error');
        }
        return;
      }
      if (_disposed) return;
      switch (turn.kind) {
        case .done:
          _stops = 0;
          _state.ran(turn.ran);
        case .stopped:
          _stops++;
          if (keepsStopping) notifyListeners();
        case .canceled:
          break;
        case .idle:
          if (!_again) return;
      }
    }
  }

  Future<void> _do(Future<void> Function() act) async {
    try {
      await act();
    } on Object catch (error) {
      if (!_disposed) _state.report('Liquid could not do this: $error');
    }
  }

  Future<void> load() {
    offers.end();
    return _do(_state.workspace.loadModel);
  }

  Future<void> pause() => _do(_state.workspace.pauseModel);

  Future<void> remove() => _do(_state.workspace.removeModel);

  void tryAgain() {
    _stops = 0;
    notifyListeners();
    _goOn();
  }

  Future<void> stop(String automation) => _do(() async {
    await _state.workspace.confirmAsks(
      confirmed: const [],
      declined: [
        for (final row in _waiting)
          if (row.automation == automation && row.confirmed) row.id,
      ],
    );
    await _state.workspace.cancelModel();
  });

  Future<bool> startOutside(BridgeStart start) async {
    try {
      return await _state.workspace.startOutside(start: start.id);
    } on Object catch (error) {
      _state.report('Liquid did not start this agent: $error');
      return false;
    }
  }

  Future<String?> setUp({
    required String table,
    required String name,
    required BridgeFill fill,
    bool emptyNow = false,
    bool everyNew = false,
    bool start = true,
  }) async {
    final String id;
    final setup = BridgeAutomationSetup(
      name: name,
      trigger: BridgeTrigger(kind: .rowAdded, table: table),
      conditions: const [],
      steps: [fillStep(fill)],
    );
    try {
      final made = await _state.apply(
        mutation(.createAutomation, automationSetup: setup),
      );
      id = made.automation!;
    } on Object {
      return null;
    }
    if (!start) return id;
    if (everyNew) {
      try {
        final now = await _state.automationNow(id);
        if (!sameContent(now.setup, setup)) throw 'The setup changed.';
        final switched = await _state.apply(
          mutation(
            .setAutomationOn,
            automation: id,
            on: true,
            named: [now.mark],
          ),
          shouldReport: unreported,
        );
        if (switched.action.isEmpty) throw 'The setup changed.';
      } on Object catch (error) {
        _state.report(
          'Liquid created “$name” but could not switch it on. $error',
        );
        _state.showAutomation?.call(id);
        return id;
      }
    }
    if (emptyNow) await fillEmptyRows(id);
    if (!(_model?.ready ?? false)) await load();
    return id;
  }

  Future<void> fillEmptyRows(String automation) => _do(
    () => _state.direct(
      (workspace) => workspace.fillEmptyRows(automation: automation),
      (_) => null,
    ),
  );
}

BridgeStep fillStep(BridgeFill fill) =>
    BridgeStep(kind: .fill, cells: const [], fill: fill);

enum OfferPlace() {
  table,
  automation,
}

typedef _Place = ({List<String> days, bool hidden});

class ModelOffers(final WorkspaceState _state, final LocalModelState _local)
    extends ChangeNotifier {
  static const _key = 'model offers';
  static const _daysShown = 2;
  static const _new = (days: <String>[], hidden: false);

  @visibleForTesting
  static DateTime Function() now = DateTime.now;

  final _places = <OfferPlace, _Place>{};
  final _claims = <(Object, OfferPlace)>[];
  var _loaded = false;
  var _ended = false;
  var _disposed = false;

  @override
  void dispose() {
    _disposed = true;
    super.dispose();
  }

  Future<void> read() async {
    try {
      final kept = await _state.workspace.remembered(key: _key);
      if (jsonDecode(kept ?? '{}') case final Map<String, Object?> json) {
        _ended = json['ended'] == true;
        for (final place in OfferPlace.values) {
          if (json[place.name] case {
            'days': final List<Object?> days,
            'hidden': final bool hidden,
          }) {
            _places[place] = (days: [...days.whereType()], hidden: hidden);
          }
        }
      }
    } on Object {
      _ended = true;
    }
    if (_disposed) return;
    _loaded = true;
    notifyListeners();
  }

  _Place _at(OfferPlace place) => _places[place] ?? _new;

  String get _today {
    final now = ModelOffers.now();
    return '${now.year}-${now.month}-${now.day}';
  }

  bool allows(OfferPlace place) {
    final (:days, :hidden) = _at(place);
    return _loaded &&
        !_ended &&
        !hidden &&
        !touchFirst &&
        _local.model?.stage == .missing &&
        (days.length < _daysShown || days.last == _today);
  }

  void claim(Object token, OfferPlace place) {
    _claims.add((token, place));
    notifyListeners();
  }

  void release(Object token) {
    _claims.removeWhere((claim) => claim.$1 == token);
    if (!_disposed) notifyListeners();
  }

  bool shows(Object token, OfferPlace place) =>
      allows(place) &&
      (_claims.where((claim) => claim.$2 == .automation).lastOrNull ??
                  _claims.firstOrNull)
              ?.$1 ==
          token;

  void _set(OfferPlace place, _Place next) {
    _places[place] = next;
    _changed();
  }

  void _changed() {
    notifyListeners();
    unawaited(
      _state.workspace
          .remember(
            key: _key,
            value: jsonEncode({
              'ended': _ended,
              for (final MapEntry(:key, :value) in _places.entries)
                key.name: {'days': value.days, 'hidden': value.hidden},
            }),
          )
          .then((_) {}, onError: (Object _) {}),
    );
  }

  void seen(OfferPlace place) {
    final (:days, :hidden) = _at(place);
    if (days.contains(_today)) return;
    _set(place, (days: [...days, _today], hidden: hidden));
  }

  void clicked(OfferPlace place) => _set(place, _new);

  void hide(OfferPlace place) {
    if (_ended) return;
    _set(place, (days: const [], hidden: true));
    if (OfferPlace.values.every((place) => _at(place).hidden)) {
      end();
      _state.inform(
        'No more offers for the local model. You find it in Settings.',
      );
    }
  }

  void end() {
    if (_ended) return;
    _ended = true;
    _changed();
  }
}
