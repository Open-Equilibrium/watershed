import 'package:flutter/foundation.dart';

import '../rust/api/attachments.dart';
import '../rust/api/events.dart';
import '../rust/api/thread.dart';
import '../rust/api/timeline.dart';
import 'session_statistics.dart';

class ItemView {
  ItemView({
    required this.id,
    required this.kind,
    required this.turn,
    this.turnEnd,
    this.routine,
    this.requestId,
    this.messageId,
    this.warning = false,
    this.opening = BridgeOpening.none,
    this.freshSession = false,
  });

  final int id;
  final BridgeItemKind kind;

  final int turn;

  final BridgeTurn? turnEnd;

  final String? routine;
  String? requestId;
  BridgeMcpSignIn? mcpSignIn;
  final String? messageId;
  final bool warning;
  final BridgeOpening opening;
  final bool freshSession;
  final ValueNotifier<String> text = ValueNotifier('');

  final ValueNotifier<ItemFacts> facts = ValueNotifier(noFacts);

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
    mcpSignIn = item.mcpSignIn;
    facts.value = (
      tool: item.tool,
      target: item.target,
      used: item.used,
      event: item.event,
      atMs: item.atMs ?? facts.value.atMs,
      files: item.files.isEmpty ? facts.value.files : item.files,
      sizes: item.sizes.isEmpty ? facts.value.sizes : item.sizes,
    );
  }

  void end(BridgeItem item) {
    final known = facts.value;
    facts.value = (
      tool: known.tool,
      target: known.target,
      used: known.used,
      event: known.event,
      atMs: item.atMs ?? known.atMs,
      files: item.files,
      sizes: item.sizes,
    );
    outcome.value = (
      state: item.declined
          ? StepStatus.declined
          : item.stopped
          ? StepStatus.stopped
          : item.failed
          ? StepStatus.failed
          : StepStatus.completed,
      durationMs: item.durationMs,
    );
  }

  StepStatus get state => outcome.value?.state ?? StepStatus.running;
}

enum StepStatus { running, completed, failed, declined, stopped }

typedef ItemOutcome = ({StepStatus state, int? durationMs});

typedef ItemFacts = ({
  String? tool,
  String? target,
  BridgeToolUse? used,
  BridgeChatEvent? event,
  int? atMs,
  List<BridgeAttachment> files,
  List<BridgeMediaSize> sizes,
});

const ItemFacts noFacts = (
  tool: null,
  target: null,
  used: null,
  event: null,
  atMs: null,
  files: [],
  sizes: [],
);

const idleActivity = BridgeThreadActivity(background: []);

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
