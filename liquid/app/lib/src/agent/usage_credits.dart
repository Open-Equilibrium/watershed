import 'package:flutter/foundation.dart';

import '../rust/api/usage.dart';
import '../session/session_state.dart';
import 'usage_limits.dart';

typedef CreditRead = ({
  Redeem redeem,
  List<BridgeProviderLimits>? limits,
  String? problem,
});

typedef CreditHold = ({bool using, String reason});

class _Use {
  _Use(this.account, this.window);

  final LimitAccount account;
  final String window;
  String? outcome;
  int? answeredAt;
  var running = true;
  var freed = false;
}

final _uses = Expando<CreditUses>();

class CreditUses extends ChangeNotifier {
  CreditUses._(this._state);

  factory CreditUses.of(SessionState state) {
    final owner = state.main ?? state;
    return _uses[owner] ??= CreditUses._(owner);
  }

  final SessionState _state;

  final _spent = <_Use>[];
  var _marks = 0;

  CreditRead? read;

  int mark() => ++_marks;

  CreditHold? hold(LimitAccount account) {
    for (final use in _spent) {
      if (use.freed || !use.account.sharesSubscription(account)) continue;
      return use.running
          ? (using: true, reason: 'Using reset credit…')
          : (
              using: false,
              reason:
                  'Read the limits of '
                  '${_state.hostNameOf(use.account.redeem.host)} again first',
            );
    }
    return null;
  }

  String? status(LimitAccount account, [String? window]) {
    for (final use in _spent) {
      if ((window == null || use.window == window) &&
          use.account.sharesSubscription(account)) {
        return use.outcome ?? 'Using reset credit…';
      }
    }
    return null;
  }

  void readSucceeded(String? host, String? environment, int startedAt) {
    var freed = false;
    for (final use in _spent) {
      final redeem = use.account.redeem;
      final answeredAt = use.answeredAt;
      if (use.freed || answeredAt == null || startedAt < answeredAt) continue;
      if (redeem.host != host || redeem.environment != environment) continue;
      use.freed = freed = true;
    }
    if (freed) notifyListeners();
  }

  void forgetAnswered() =>
      _spent.removeWhere((use) => use.freed && !use.running);

  Future<void> use(
    LimitAccount account,
    String window,
    String? creditId,
  ) async {
    final redeem = account.redeem;
    final use = _Use(account, window);
    _spent
      ..removeWhere((old) => old.account.sharesSubscription(account))
      ..add(use);
    notifyListeners();
    try {
      final host = _state.liveHost(redeem.host, redeem.environment);
      try {
        use.outcome = resetOutcome(
          await host.useResetCredit(
            redeem.instance,
            redeem.source == null ? creditId : account.hubCredit,
            source: redeem.source,
          ),
        );
      } on Object catch (error) {
        use.outcome = '$error';
      }
      use.answeredAt = mark();
      notifyListeners();
      final started = mark();
      final limits = await host.usageLimits(fresh: true);
      read = (redeem: redeem, limits: limits, problem: null);
      readSucceeded(redeem.host, redeem.environment, started);
    } on Object catch (error) {
      if (use.answeredAt == null) {
        use.outcome = '$error';
        use.freed = true;
      } else {
        read = (redeem: redeem, limits: null, problem: '$error');
      }
    }
    use.running = false;
    notifyListeners();
  }
}
