import 'package:flutter/foundation.dart';

import '../rust/api/usage.dart';
import '../session/session_state.dart';
import 'usage_limits.dart';

typedef CreditRead = ({
  Redeem redeem,
  List<BridgeProviderLimits>? limits,
  String? problem,
});

typedef _Use = ({String window, String? outcome, bool pending});

final _uses = Expando<CreditUses>();

class CreditUses extends ChangeNotifier {
  CreditUses._(this._state);

  factory CreditUses.of(SessionState state) =>
      _uses[state] ??= CreditUses._(state);

  final SessionState _state;

  final _spent = <Redeem, _Use>{};

  CreditRead? read;

  bool pending(Set<Redeem> account) =>
      account.any((redeem) => _spent[redeem]?.pending ?? false);

  String? status(Set<Redeem> account, String window) {
    for (final redeem in account) {
      final use = _spent[redeem];
      if (use != null && use.window == window) {
        return use.outcome ?? 'Using reset credit…';
      }
    }
    return null;
  }

  void forgetAnswered() => _spent.removeWhere((_, use) => !use.pending);

  Future<void> use(Redeem redeem, String window, String? creditId) async {
    void show(String? outcome, {required bool pending}) {
      _spent[redeem] = (window: window, outcome: outcome, pending: pending);
      notifyListeners();
    }

    show(null, pending: true);
    String? outcome;
    try {
      final host = _state.liveHost(redeem.host, redeem.environment);
      try {
        outcome = resetOutcome(
          await host.useResetCredit(redeem.instance, creditId),
        );
      } on Object catch (error) {
        outcome = '$error';
      }
      show(outcome, pending: true);
      final limits = await host.usageLimits(fresh: true);
      read = (redeem: redeem, limits: limits, problem: null);
    } on Object catch (error) {
      if (outcome == null) {
        outcome = '$error';
      } else {
        read = (redeem: redeem, limits: null, problem: '$error');
      }
    }
    show(outcome, pending: false);
  }
}
