import 'dart:async';

import 'package:flutter/foundation.dart';

import '../diff/diff_settings.dart';
import '../rust/api/conversation.dart';
import '../rust/api/workspace.dart';
import '../session/session_state.dart';
import '../workspace/workspace_state.dart';
import 'agent_cards.dart';
import 'chat_settings.dart';
import 'thread_beside.dart';

export 'thread_beside.dart' show ConversationPlace, hostGrace;

const _titleRunes = 250;

class ConversationBlocks {
  ConversationBlocks({
    required this.main,
    required this.onDiff,
    required this.onHosts,
    required this.onRun,
    required this.onTerminal,
    required this.diffSettings,
    this.cards,
    this.chatSettings,
    this.openCode,
  });

  final SessionState main;
  final AgentCards? cards;
  final ChatSettingsController? chatSettings;
  final ValueChanged<String>? openCode;
  final ValueChanged<int> onDiff;
  final VoidCallback onHosts;
  final ValueChanged<String> onRun;
  final ValueChanged<String> onTerminal;
  final DiffSettingsController diffSettings;

  final _held = <(String, String), ConversationBlockSession>{};
  Future<bool>? _listing;

  Future<bool> _list() =>
      _listing ??= main.loadThreads().whenComplete(() => _listing = null);

  ConversationBlockSession of(
    WorkspaceState workspace,
    String page,
    String block,
  ) => _held[(page, block)] ??= ConversationBlockSession._(
    main,
    workspace,
    page,
    block,
    _list,
    () => _held.remove((page, block))?.close(),
  );

  bool shows(HostThread listed) => _held.values.any(
    (held) =>
        held.visible &&
        held.place == ConversationPlace.shown &&
        held.isAt((environment: listed.environment, thread: listed.thread.id)),
  );

  void dispose() {
    for (final held in [..._held.values]) {
      held.close();
    }
    _held.clear();
  }
}

class ConversationBlockSession extends ThreadBeside {
  ConversationBlockSession._(
    SessionState main,
    this.workspace,
    this.page,
    this.block,
    Future<bool> Function() list,
    VoidCallback done,
  ) : super(main, list, done);

  final WorkspaceState workspace;
  final String page;
  final String block;

  BridgeConversation? _record;
  var _fresh = false;
  var _reads = 0;
  String? _followed;

  BridgeConversation? get record => _record;

  @override
  BridgeConversationThread? get conversation => _fresh ? null : _record?.thread;

  @override
  bool get loading => _record == null;

  bool get isNew => _record != null && conversation == null;

  Future<void> read() async {
    final read = ++_reads;
    final answer = await workspace.read(
      query(BridgeQueryKind.conversation, page: page, block: block),
    );
    if (closed || read != _reads) return;
    _record = answer.conversation;
    sync();
  }

  Future<void> choose(HostThread listed) {
    final environment = main.environmentOf(listed.address);
    if (environment == null) return Future.value();
    if (session?.composerDrafts case final drafts? when isNew) {
      final chosen = draftOfThread((
        environment: environment,
        thread: listed.thread.id,
      ));
      final unsent = drafts.composer.text.trim();
      if (unsent.isNotEmpty) main.composerDrafts.merge(chosen, unsent);
      main.composerDrafts.moveKeys(drafts.key, chosen);
    }
    return _keep(
      BridgeConversationThread(
        address: listed.address,
        environment: environment,
        thread: listed.thread.id,
        title: _clipped(listed.thread.title),
      ),
    );
  }

  void startNew() {
    _fresh = true;
    sync();
  }

  Future<void> _keep(BridgeConversationThread next) async {
    _fresh = false;
    _reads++;
    final known = _record?.thread == next;
    _record = BridgeConversation(thread: next, height: _record?.height);
    sync();
    if (known) return;
    try {
      await workspace.apply(
        mutation(
          BridgeMutationKind.setConversation,
          page: page,
          block: block,
          conversation: next,
        ),
      );
    } on Object {
      if (!closed) await read().onError((_, _) {});
    }
  }

  @override
  void startDraft() {
    if (bound case final thread? when thread.draft || thread.starting.value) {
      return;
    }
    drop();
    unawaited(open().loadStart());
  }

  @override
  void startedOrNot() {
    final thread = bound!;
    if (thread.starting.value) return;
    final environment = thread.key.environment;
    if (thread.draft || environment == null) return Timer.run(sync);
    unawaited(
      _keep(
        BridgeConversationThread(
          address: thread.address,
          environment: environment,
          thread: thread.key.thread,
          title: _clipped(thread.sessionTitle.value ?? ''),
        ),
      ),
    );
  }

  @override
  void titled() {
    sync();
    final thread = bound;
    final title = _clipped(thread?.sessionTitle.value ?? '');
    if (thread == null ||
        thread.draft ||
        thread.starting.value ||
        title.isEmpty ||
        title == conversation?.title ||
        title == _followed ||
        !isAt(thread.key)) {
      return;
    }
    _followed = title;
    unawaited(
      workspace
          .apply(
            mutation(
              BridgeMutationKind.followConversationTitle,
              page: page,
              block: block,
              text: title,
            ),
            shouldReport: (_) => false,
          )
          .then<void>((_) {}, onError: (Object _) {}),
    );
  }
}

String _clipped(String title) =>
    String.fromCharCodes(title.runes.take(_titleRunes));
