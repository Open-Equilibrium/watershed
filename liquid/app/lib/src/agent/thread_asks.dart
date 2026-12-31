import 'package:flutter/material.dart';

import '../rust/api/events.dart';
import '../session/session_state.dart';
import 'agent_ask.dart';
import 'approval_ask.dart';
import 'link_ask.dart';
import 'mcp_sign_in.dart';
import 'move_ask.dart';
import 'question_ask.dart';
import 'secret_ask.dart';

extension AskingThread on ThreadSession {
  AskHead headed(SessionState state, String id, IconData icon, String title) =>
      AskHead(
        state: state,
        id: id,
        icon: icon,
        title: title,
        asker:
            state.agents.hostedOf(this)?.name ??
            (sessionBuiltIn.value ? 'Tide' : 'The agent'),
        thread: key,
      );
}

bool _answers(ThreadSession thread) =>
    thread.session != null &&
    !thread.readOnly &&
    thread.handoff.value == null &&
    !(thread.listed?.thread.signals.providerSubagent ?? false);

BridgeRequest? questionOf(ThreadSession thread) => thread.requests.value
    .where((request) => request.approval == null)
    .firstOrNull;

Listenable threadAsksOf(SessionState state, ThreadSession thread) =>
    Listenable.merge([
      thread.requests,
      thread.secretRequest,
      thread.handoff,
      thread.items,
      thread.openFailed,
      thread.sessionBuiltIn,
      state.agents.list,
      state.recent,
      state.outcomes,
    ]);

AskCard? eventAsk(SessionState state, ThreadSession thread, ItemView item) {
  if (thread.readOnly) return null;
  final asked = item.mcpSignIn;
  if (asked != null && asked.requested && !thread.mcpSignedIn(asked)) {
    return SignInAsk(state, thread, asked, '${item.id}');
  }
  final event = item.facts.value.event;
  return switch ((event?.request, event?.link)) {
    (final request?, _) => MoveAsk(state, thread, event!, request),
    (_, final link?)
        when !state.outcomes.value.containsKey((thread.key, 'link', link)) =>
      LinkAsk(state, thread, event!, link),
    _ => null,
  };
}

List<AskCard> threadAsks(SessionState state, ThreadSession thread) => [
  if (_answers(thread)) ...[
    for (final request in thread.requests.value)
      if (request.approval != null) ApprovalAsk(state, thread, request),
    if (questionOf(thread) case final request?)
      QuestionAsk(state, thread, request),
  ],
  if (thread.secretRequest.value case final request?
      when !thread.readOnly &&
          !state.outcomes.value.containsKey((thread.key, 'secret', request.id)))
    SecretAsk(state, thread, request),
  for (final item in thread.items.value) ?eventAsk(state, thread, item),
];

List<Widget> endedAsks(
  SessionState state,
  bool Function(Object id, AskOutcome ended) shown,
) => [
  for (final MapEntry(key: id, value: ended) in state.outcomes.value.entries)
    if (shown(id, ended)) AskLine.of(ended, key: ValueKey('ended $id')),
];
