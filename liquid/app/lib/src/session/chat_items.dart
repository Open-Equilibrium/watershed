import 'package:flutter/foundation.dart';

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

  void update(BridgeItem item) {
    steps.value = item.steps;
    steer.value = item.steer;
    render.value = item.render;
    sent.value = item.sent;
    requestId = item.requestId;
  }

  void end(BridgeItem item) => outcome.value = (
    failed: item.failed,
    stopped: item.stopped,
    durationMs: item.durationMs,
  );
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
