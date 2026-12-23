import 'dart:async';

import '../rust/api/events.dart';
import '../session/session_state.dart';

bool isForkCommand(String typed) => typed.trim().toLowerCase() == '/fork';

const sideCommand = 'side';
const byTheWayCommand = 'btw';

final _aside = RegExp(
  '^/(?:$sideCommand|$byTheWayCommand)(?=\\s|\$)[^\\S\\n]*([\\s\\S]*)\$',
  caseSensitive: false,
);

String? asidePrompt(String typed) =>
    _aside.firstMatch(typed.trim())?.group(1)?.trim();
const clearCommand = 'clear';

bool isClearCommand(String typed) =>
    typed.trim().toLowerCase() == '/$clearCommand';

bool isCompactCommand(String typed) =>
    RegExp(r'^/compact(\s|$)', caseSensitive: false).hasMatch(typed.trim());

const usageLimitsCommand = 'usage-limits';

bool isUsageLimitsCommand(String typed) =>
    typed.trim().toLowerCase() == '/$usageLimitsCommand';

int? latestReplyTurn(ThreadSession thread) => thread.items.value.reversed
    .where(
      (item) =>
          item.kind == BridgeItemKind.assistantMessage &&
          item.outcome.value != null,
    )
    .firstOrNull
    ?.turn;

void forkLatest(SessionState state, {required void Function() clear}) {
  final turn = latestReplyTurn(state.thread);
  if (turn == null) {
    state.notify(NoticeLevel.info, 'Cannot fork from the last response.');
    return;
  }
  clear();
  unawaited(state.thread.fork(turn));
}
