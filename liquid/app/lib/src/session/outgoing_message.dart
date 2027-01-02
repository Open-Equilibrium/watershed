import 'package:flutter/foundation.dart' show listEquals;

import '../rust/api/attachments.dart';
import '../rust/api/session.dart';
import '../rust/api/thread_tools.dart';
import 'assistant_citation.dart';
import 'draft_context.dart';
import 'unsent_drafts.dart';

typedef DraftKey = ({String? environment, String? thread, bool newAgent});

typedef SendAttempt = ({String environment, String thread, String? parent});

class AgentCreation(final SendAttempt? at, var BridgeSetChoice choice);

typedef StartHost = ({String? address, String? environment});
typedef ModelTarget = ({String thread, StartHost at, List<Object?>? sent});

enum MessageRoute() {
  thread,
  side,
  mention,
}

class OutgoingMessage(
  var DraftKey key,
  final String text, {
  String? prompt,
  final AssistantCitation? reply,
  final List<BridgeAttachment> attachments = const [],
  List<String>? files,
  final void Function()? reattach,
  final List<BridgeReviewComment> reviewComments = const [],
  final List<BridgeThreadReference> threads = const [],
  var String? id,
  var SendAttempt? attempt,
  var MessageRoute? route,
  var String? recipient,
  var bool fresh = false,
  var bool keepHistory = false,
  var bool compact = false,
}) {
  this
    : prompt = prompt ?? text,
      files = files ?? [for (final file in attachments) file.name];

  final String prompt;
  final List<String> files;
  var targets = <(String, String), ModelTarget>{};
  AgentCreation? creation;
  bool retrying = false;
  bool warned = false;
  bool unknown = false;
  bool dispatching = false;
  bool unverifiable = false;
  bool cancelled = false;

  String? get quote => reply == null ? null : assistantCitationLink(reply!);

  String get preview => text.trim().isNotEmpty
      ? text
      : files.firstOrNull ??
            threads.firstOrNull?.title ??
            reviewComments.firstOrNull?.text ??
            '';

  bool get empty =>
      text.trim().isEmpty &&
      files.isEmpty &&
      reviewComments.isEmpty &&
      threads.isEmpty;

  bool _unchanged(OutgoingMessage before) =>
      before.text.trim() == text.trim() &&
      before.quote == quote &&
      listEquals(before.files, files) &&
      listEquals(before.reviewComments, reviewComments) &&
      listEquals(before.threads, threads) &&
      (attachments.isEmpty ||
          before.attachments.isEmpty ||
          listEquals(before.attachments, attachments));

  void retryIfUnchanged(OutgoingMessage? before) {
    if (before == null || !_unchanged(before)) return;
    targets = before.targets;
    route = before.route;
    recipient = before.recipient;
    warned = before.warned;
    unverifiable =
        before.unverifiable ||
        before.unknown && attachments.isNotEmpty && before.attachments.isEmpty;
    retrying = before.id != null;
    id = before.id;
    attempt = before.attempt;
    unknown = before.unknown;
  }

  SavedDraft toJson() => {
    'text': text,
    'retry': ?id,
    if (id != null && !unknown && !dispatching) 'planned': true,
    if (creation?.at ?? attempt case final at?)
      'attempt': [at.environment, at.thread, at.parent],
    if (creation case AgentCreation(:final choice))
      'agentSet': choice.kind == .defaultSet ? true : choice.id,
    if (!key.newAgent) 'route': ?route?.name,
    'recipient': ?recipient,
    if (fresh) 'fresh': true,
    if (keepHistory) 'keepHistory': true,
    if (targets.isNotEmpty)
      'tried': [
        for (final MapEntry(key: (instance, model), value: t)
            in targets.entries)
          [instance, model, t.thread, t.at.address, t.at.environment],
      ],
    'reply': ?quote,
    'files': files,
    if (reviewComments.isNotEmpty)
      'reviews': reviewComments.map(reviewCommentJson).toList(),
    if (threads.isNotEmpty)
      'threads': threads.map(threadReferenceJson).toList(),
  };

  static OutgoingMessage restore(DraftKey key, SavedDraft entry) {
    final message = OutgoingMessage(
      key,
      entry['text'] as String? ?? '',
      id: entry['retry'] as String?,
      route: MessageRoute.values
          .where((r) => r.name == entry['route'])
          .firstOrNull,
      recipient: entry['recipient'] as String?,
      fresh: entry['fresh'] == true,
      keepHistory: entry['keepHistory'] == true,
      reply: assistantCitationsIn(entry['reply'] as String? ?? '')
          .firstOrNull
          ?.citation,
      files: [...?(entry['files'] as List<Object?>?)?.whereType<String>()],
      reviewComments: [
        for (final value in entry['reviews'] as List? ?? const [])
          ?reviewCommentOf(value),
      ],
      threads: [
        for (final value in entry['threads'] as List? ?? const [])
          ?threadReferenceOf(value),
      ],
    )..unknown = entry['retry'] != null && entry['planned'] != true;
    if (entry['attempt'] case [
      String environment,
      String thread,
      String? parent,
    ]) {
      message.attempt = (
        environment: environment,
        thread: thread,
        parent: parent,
      );
    } else if (key.newAgent && message.route == .thread) {
      message.unknown = true;
    }
    if (message.unknown) {
      message.route ??= entry['side'] == null ? .thread : .side;
    }
    if (key.newAgent &&
        (message.unknown ||
            message.attempt != null ||
            entry.containsKey('agentSet'))) {
      message.creation = AgentCreation(
        message.attempt,
        switch (entry['agentSet']) {
          true => const BridgeSetChoice(kind: .defaultSet),
          String id => BridgeSetChoice(kind: .oneSet, id: id),
          _ => const BridgeSetChoice(kind: .noSet),
        },
      );
      message.attempt = null;
    }
    final start = entry['start'];
    final tried =
        entry['tried'] ?? (start is SavedDraft ? start['tried'] : null);
    if (tried is List) {
      for (final item in tried) {
        if (item case [
          String instance,
          String model,
          String thread,
          String? address,
          String? environment,
        ]) {
          message.targets[(instance, model)] = (
            thread: thread,
            at: (address: address, environment: environment),
            sent: const [],
          );
        }
      }
    }
    return message;
  }
}
