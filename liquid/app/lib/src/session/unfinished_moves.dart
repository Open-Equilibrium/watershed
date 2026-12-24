import 'package:flutter/foundation.dart';

import '../rust/api/handoff.dart';
import 'backend.dart';
import 'reads.dart';

typedef UnfinishedMove = ({
  String? address,
  HostBackend host,
  BridgeUnfinishedMove move,
  bool arrived,
});

typedef _Host = ({HostBackend backend, String environment, OwedRead read});

class UnfinishedMoves() extends ChangeNotifier {
  final _hosts = <String?, _Host>{};
  final _moves = <String?, List<BridgeUnfinishedMove>>{};

  UnfinishedMove? of(({String? environment, String thread}) key) {
    final (:environment, :thread) = key;
    UnfinishedMove? came;
    for (final MapEntry(key: address, value: host) in _hosts.entries) {
      for (final move in _moves[address] ?? const <BridgeUnfinishedMove>[]) {
        UnfinishedMove told({required bool arrived}) => (
          address: address,
          host: host.backend,
          move: move,
          arrived: arrived,
        );
        if (host.environment == environment && move.thread == thread) {
          return told(arrived: false);
        }
        if (move.environment == environment && move.arrivedAs == thread) {
          came ??= told(arrived: true);
        }
      }
    }
    return came;
  }

  Future<void> put(String? address, HostBackend host, String environment) {
    remove(address);
    final read = OwedRead(() async {
      final List<BridgeUnfinishedMove> moves;
      try {
        moves = await host.unfinishedMoves();
      } on Object catch (_) {
        return false;
      }
      if (identical(_hosts[address]?.backend, host)) _show(address, moves);
      return true;
    });
    _hosts[address] = (backend: host, environment: environment, read: read);
    return read();
  }

  Future<void> read(String? address) => _hosts[address]?.read() ?? .value();

  void remove(String? address) {
    _hosts.remove(address);
    _show(address, const []);
  }

  void _show(String? address, List<BridgeUnfinishedMove> moves) {
    if (listEquals(_moves[address] ?? const [], moves)) return;
    _moves[address] = moves;
    notifyListeners();
  }
}
