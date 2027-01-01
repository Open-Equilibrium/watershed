import 'dart:async';

import 'package:flutter/foundation.dart';

import '../diff/diff_settings.dart';
import '../rust/third_party/liquid_core.dart';
import '../session/session_state.dart';
import '../workspace/workspace_state.dart';
import 'agent_cards.dart';
import 'chat_settings.dart';
import 'thread_beside.dart';

export 'thread_beside.dart' show ConversationPlace, hostGrace;

const _titleRunes = 250;

class ConversationBlocks({
  required final SessionState main,
  required final ValueChanged<int> onDiff,
  required final VoidCallback onHosts,
  required final ValueChanged<String> onRun,
  required final ValueChanged<String> onTerminal,
  required final DiffSettingsController diffSettings,
  final AgentCards? cards,
  final ChatSettingsController? chatSettings,
  final ValueChanged<String>? openCode,
}) {
  final _held = <(String, String), ConversationBlockSession>{};
  Future<bool>? _listing;
  final status = ValueNotifier(RunStatus.idle);

  void _updateStatus() {
    var next = RunStatus.idle;
    for (final held in _held.values) {
      if (!held.visible || held.place != .shown) continue;
      final value = held.session?.thread.status.value;
      if (value == RunStatus.waitingForYou) {
        next = RunStatus.waitingForYou;
        break;
      }
      if (value == RunStatus.running) next = RunStatus.running;
    }
    status.value = next;
  }

  Future<bool> _list() =>
      _listing ??= main.loadThreads().whenComplete(() => _listing = null);

  ConversationBlockSession of(
    WorkspaceState workspace,
    String page,
    String block,
  ) => _held[(page, block)] ??= ._(
    main,
    workspace,
    page,
    block,
    _list,
    _updateStatus,
    () => _held.remove((page, block))?.close(),
  );

  bool shows(HostThread listed) => _held.values.any(
    (held) =>
        held.visible &&
        held.place == .shown &&
        held.isAt((environment: listed.environment, thread: listed.thread.id)),
  );

  void dispose() {
    for (final held in [..._held.values]) {
      held.close();
    }
    _held.clear();
    status.dispose();
  }
}

class ConversationBlockSession._(
  super.main,
  final WorkspaceState workspace,
  final String page,
  final String block,
  super.list,
  final VoidCallback _updateStatus,
  super.done,
) extends ThreadBeside {
  ValueListenable<RunStatus>? _status;

  @override
  void sync() {
    if (closed) return;
    super.sync();
    final next = bound?.status;
    if (_status != next) {
      _status?.removeListener(_updateStatus);
      _status = next;
      next?.addListener(_updateStatus);
    }
    _updateStatus();
  }

  Conversation? _record;
  var _fresh = false;
  var _reads = 0;
  String? _followed;

  BlockPlace get _at => (page: page, block: block);

  Conversation? get record => _record;

  @override
  ConversationThread? get conversation => _fresh ? null : _record?.thread;

  @override
  bool get loading => _record == null;

  bool get isNew => _record != null && conversation == null;

  Future<void> read() async {
    final read = ++_reads;
    final answer = await workspace.read(
      query(.conversation, page: page, block: block),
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
      drafts.replace('');
    }
    return _keep(
      ConversationThread(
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

  Future<void> _keep(ConversationThread next) async {
    _fresh = false;
    _reads++;
    final known = _record?.thread == next;
    _record = Conversation(thread: next, height: _record?.height);
    sync();
    if (known) return;
    try {
      await workspace.apply(
        mutation(
          .setConversation,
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
    final session = open()..block = _at;
    if (main.blockDrafts.remove(_at) case final kept?) {
      final drafts = session.composerDrafts;
      drafts.restore(drafts.key, drafts.take(kept));
    }
    unawaited(session.loadStart());
  }

  @override
  void drop() {
    _status?.removeListener(_updateStatus);
    _status = null;
    if (session case final session?
        when session.thread.draft && !session.composerDrafts.idle) {
      main.blockDrafts[_at] = session.composerDrafts.key;
      session.composerDrafts.release();
    }
    super.drop();
  }

  @override
  void startedOrNot() {
    final thread = bound!;
    if (thread.starting.value) return;
    final environment = thread.key.environment;
    if (thread.draft || environment == null) return Timer.run(sync);
    unawaited(
      _keep(
        ConversationThread(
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
              .followConversationTitle,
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

String _clipped(String title) => .fromCharCodes(title.runes.take(_titleRunes));
