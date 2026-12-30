import 'package:flutter/foundation.dart';

import '../rust/api/attachments.dart';
import '../rust/api/events.dart';
import '../rust/api/thread.dart';
import '../rust/api/timeline.dart';
import '../rust/third_party/meta_harness_core.dart';

class ItemView({
  required final int id,
  required final ItemKind kind,
  required final int turn,
  final int? place,
  final BridgeTurn? turnEnd,
  final String? routine,
  var String? requestId,
  final String? messageId,
  final bool warning = false,
  final BridgeOpening opening = .none,
  final bool freshSession = false,
}) {
  BridgeMcpSignIn? mcpSignIn;
  var readAt = 0;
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
          ? .declined
          : item.stopped
          ? .stopped
          : item.failed
          ? .failed
          : .completed,
      durationMs: item.durationMs,
    );
  }

  StepStatus get state => outcome.value?.state ?? .running;
}

enum StepStatus() {
  running,
  completed,
  failed,
  declined,
  stopped,
}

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
class const SessionTotals({final int input = 0, final int output = 0}) {
  SessionTotals add(BridgeUsage usage) => SessionTotals(
    input: input + usage.input + usage.cacheRead + usage.cacheWrite,
    output: output + usage.output,
  );
}
