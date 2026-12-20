import 'package:flutter/foundation.dart';

import '../format.dart';
import '../rust/api/events.dart';
import '../rust/api/thread.dart';
import 'session_statistics.dart';

class ItemView {
  ItemView({
    required this.id,
    required this.kind,
    required this.turn,
    this.tool,
    this.target,
    this.turnEnd,
    this.marker,
    this.routine,
    this.requestId,
    this.messageId,
    this.warning = false,
    this.opening = BridgeOpening.none,
  });

  final int id;
  final BridgeItemKind kind;

  final int turn;
  final String? tool;

  final String? target;

  final BridgeTurn? turnEnd;

  final String? marker;

  final String? routine;
  String? requestId;
  final String? messageId;
  final bool warning;
  final BridgeOpening opening;
  final ValueNotifier<String> text = ValueNotifier('');

  final ValueNotifier<ItemOutcome?> outcome = ValueNotifier(null);

  final ValueNotifier<BridgeHtmlRender?> render = ValueNotifier(null);

  final ValueNotifier<BridgeSteer?> steer = ValueNotifier(null);

  final ValueNotifier<String?> sent = ValueNotifier(null);

  final ValueNotifier<List<BridgeTaskStep>> steps = ValueNotifier(const []);
}

typedef ItemOutcome = ({bool failed, bool stopped, int? durationMs});

@immutable
class SessionTotals {
  const SessionTotals({this.input = 0, this.output = 0});

  final int input;
  final int output;

  SessionTotals add(BridgeUsage usage) => SessionTotals(
    input: input + promptTokens(usage),
    output: output + usage.output,
  );
}
