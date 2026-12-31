import 'dart:async';

import 'package:flutter/foundation.dart';

import '../rust/api/automation.dart';
import '../rust/api/local_model.dart';
import '../rust/third_party/liquid_core.dart';
import 'workspace_state.dart';

class FillTrial(final WorkspaceState _state) extends ChangeNotifier {
  static const fewest = 10;

  String? _looked;
  List<String>? _rows;
  String? _asked;
  List<({int filled, int wrong})> _counts = const [];
  var _done = 0;
  var _total = 0;
  var _run = 0;
  var _running = false;
  var _disposed = false;

  int? get sorted => _rows?.length;

  bool get running => _running;

  int get done => _done;

  int get total => _total;

  @override
  void dispose() {
    _disposed = true;
    stop();
    super.dispose();
  }

  static String _question(String table, BridgeFill fill) => [
    table,
    ...fill.read,
    '',
    ...fill.fill,
    '',
    '${fill.like}',
    fill.instruction,
  ].join('\n');

  void look(String table, BridgeFill fill) {
    final looked = [table, ...fill.fill].join('\n');
    if (looked == _looked) return;
    _looked = looked;
    _rows = null;
    unawaited(_look(table, fill));
  }

  Future<List<String>?> _look(String table, BridgeFill fill) async {
    final looked = _looked;
    try {
      final rows = await _state.workspace.trialRows(table: table, fill: fill);
      if (_disposed || looked != _looked) return null;
      _rows = rows;
      notifyListeners();
      return rows;
    } on Object catch (error) {
      if (!_disposed) _state.readFailed(error);
      return null;
    }
  }

  List<({int filled, int wrong})>? countsOf(String table, BridgeFill fill) =>
      _done > 0 && _asked == _question(table, fill) ? _counts : null;

  Future<void> run(String table, BridgeFill fill) async {
    final run = ++_run;
    bool over() => _disposed || run != _run;
    _asked = _question(table, fill);
    _counts = [for (final _ in FillLimit.values) (filled: 0, wrong: 0)];
    _done = _total = 0;
    _running = true;
    notifyListeners();
    await _state.settled;
    final rows = over() ? null : await _look(table, fill);
    if (rows != null && rows.length >= fewest && !over()) {
      _total = rows.length;
      for (final row in rows) {
        final BridgeTried tried;
        try {
          tried = await _state.workspace.tryRow(
            table: table,
            row: row,
            fill: fill,
          );
        } on Object catch (error) {
          if (!over()) _state.report('Liquid could not try this: $error');
          break;
        }
        if (over()) return;
        if (tried.kind == .idle) {
          _total--;
          continue;
        }
        if (tried.kind == .stopped) {
          _state.report('The local model stopped. Try it again.');
        }
        if (tried.kind != .done) break;
        _counts = [
          for (final (at, count) in _counts.indexed)
            (
              filled: count.filled + tried.counts[at].filled.toInt(),
              wrong: count.wrong + tried.counts[at].wrong.toInt(),
            ),
        ];
        _done++;
        notifyListeners();
      }
    }
    if (over()) return;
    _running = false;
    notifyListeners();
  }

  void stop() {
    if (!_running) return;
    _run++;
    _running = false;
    if (!_disposed) notifyListeners();
    _state.workspace.cancelModel().ignore();
  }
}
