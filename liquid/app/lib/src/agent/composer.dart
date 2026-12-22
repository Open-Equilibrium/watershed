import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../browser/browser_pick.dart';
import '../controls.dart';
import '../diff/review_comments.dart';
import '../editing/line_field.dart';
import '../editing/line_list.dart';
import '../format.dart';
import '../listening.dart';
import '../menu.dart';
import '../rust/api/events.dart';
import '../rust/api/session.dart';
import '../rust/api/thread.dart';
import '../rust/api/timeline.dart';
import '../session/assistant_citation.dart';
import '../session/composer_drafts.dart';
import '../session/pasted_keys.dart';
import '../session/session_state.dart';
import '../shortcuts/keymap.dart';
import '../text.dart';
import '../theme/glass.dart';
import '../theme/look.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'agents_section.dart';
import 'approval_card.dart';
import 'attachment_strip.dart';
import 'chat_settings.dart';
import 'citation_text.dart';
import 'composer_attachments.dart';
import 'composer_commands.dart';
import 'composer_intake.dart';
import 'composer_queue.dart';
import 'composer_stash.dart';
import 'file_tree.dart';
import 'issue_picker.dart';
import 'mention_menu.dart';
import 'mention_offers.dart';
import 'next_send.dart';
import 'next_thread.dart';
import 'pasted_key_chips.dart';
import 'primary_action.dart';
import 'prompt_history.dart';
import 'rich_text/chip_view.dart';
import 'rich_text/prompt_chips.dart';
import 'rich_text/rich_field.dart';
import 'secured_key.dart';
import 'start_page.dart';
import 'usage_limits_panel.dart';

const double actionAreaHeight = 150;

const _narrowComposer = 480.0;

const double composerFieldMaxHeight = 208;

const queuedStaysHere =
    "A queued message can't move to a side chat. Remove /side or /btw to save it.";

const browserAnnotationsWhileEditing =
    'Finish editing the queued message before sending a Browser annotation.';

class Composer extends StatefulWidget {
  const Composer({
    super.key,
    required this.state,
    required this.controller,
    this.focusNode,
    this.chatSettings,
    this.shown,
    this.openFile,
  });

  final SessionState state;
  final TextEditingController controller;
  final FocusNode? focusNode;

  final ChatSettingsController? chatSettings;

  final bool Function()? shown;

  final ValueChanged<String>? openFile;

  @override
  State<Composer> createState() => _ComposerState();
}

class _ComposerState extends State<Composer> with Listening {
  late final ThreadSession _thread;
  ({ThreadSession thread, int turn})? _edited;

  BridgeTurn? get _editing {
    final edited = _edited;
    return edited == null || !identical(edited.thread, _thread)
        ? null
        : _thread.queued.value
              .where((turn) => turn.number == edited.turn)
              .firstOrNull;
  }

  final _primary = GlobalKey<PrimaryActionState>();
  final _richField = GlobalKey<RichFieldState>();
  FocusNode? _ownFocus;
  var _submitting = 0;
  final _menus = ComposerMenus();
  late final _usage = UsageLimitsPanel(widget.state);
  late final _next = NextSend(widget.state);
  late final _mentions = MentionOffers(
    widget.state,
    onModel: () => _menus.model.currentState?.show(),
    usage: _usage,
    next: _next,
    plainDraft: () => _plainDraft,
  );
  late final _stash = ComposerStash(widget.state, write: _mentions.write);
  late final _intake = ComposerIntake(
    widget.state,
    focus: widget.focusNode,
    draft: () => mounted ? widget.controller : null,
    insert: _insert,
  );
  final _history = PromptHistory();
  late final _pastedKeys = PromptFormatter(
    onKeys: (keys) => _keys.add(keys),
    fillSecret: _thread.fillSecret,
  );
  late DraftKey _draftKey;
  ComposerAttachments get _attachments =>
      widget.state.composerDrafts.attachments;
  PastedKeys get _keys => widget.state.composerDrafts.keys;

  List<BridgeRequest> get _waitingApprovals => [
    for (final request in _thread.requests.value)
      if (request.approval != null) request,
  ];

  bool get steerFirst =>
      _waitingApprovals.isNotEmpty ||
      (widget.chatSettings?.value.followUp ?? FollowUp.steer) == FollowUp.steer;

  bool get _steers => _thread.status.value != RunStatus.idle && steerFirst;

  bool get _plainDraft =>
      _editing == null && _nothingAttached && _thread.issue.value == null;

  bool get _nothingAttached =>
      _attachments.idle &&
      _keys.isEmpty &&
      _thread.diff.comments.value.isEmpty &&
      widget.state.annotations.value.isEmpty &&
      _thread.intent.threads.value.isEmpty &&
      widget.state.composerDrafts.reply == null;

  bool get _rich =>
      (widget.chatSettings?.value ?? const ChatSettings()).richTextComposer;

  void _rebuild() => setState(() {});

  @override
  void initState() {
    super.initState();
    _thread = widget.state.thread;
    _draftKey = widget.state.composerDrafts.key;
    listen(widget.state.composerDrafts, _draftsChanged);
    listen(widget.chatSettings, _rebuild);
    listen(_mentions, _rebuild);
    listen(_stash, _rebuild);
    widget.controller.addListener(_offer);
    listen(_usage, _usageChanged);
    listen(_thread.model, _usage.follow);
    listen(_thread.model, _mentions.learnSkills);
    listen(_thread.turns, _usage.follow);
    listen(_thread.request, _usage.follow);
    listen(widget.state.agents.list, _offer);
    listen(widget.state.toolsChanged, _toolsChanged);
    listen(widget.state.annotationSend, _sendAnnotated);
    listen(widget.state.attachPaths, _intake.takeRequested);
    listen(widget.state.lastCitation, _citeAdded);
    listen(widget.state.composerMenu, _toggleMenu);
    widget.focusNode?.onKeyEvent = _keyEvent;
    HardwareKeyboard.instance.addHandler(_intake.watchPaste);
  }

  void _toggleMenu() {
    final menu = widget.state.composerMenu.value;
    if (menu == null) return;
    _menus.toggle(menu, context, widget.state);
  }

  void _citeAdded() {
    final cite = widget.state.lastCitation.value;
    if (cite == null) return;
    _insert(assistantCitationLink(cite));
  }

  void _insert(String token) {
    final value = widget.controller.value;
    final at = value.selection.isValid
        ? value.selection
        : TextSelection.collapsed(offset: value.text.length);
    widget.controller.value = TextEditingValue(
      text: value.text.replaceRange(at.start, at.end, token),
      selection: TextSelection.collapsed(offset: at.start + token.length),
    );
    widget.focusNode?.requestFocus();
  }

  bool _keysCanSend() {
    final text = widget.controller.text;
    final state = widget.state;
    final refusal =
        _keys.sendRefusal(text) ??
        (state.composerDrafts
                .hostsOfKeys(text, state.composerEnvironment)
                .any((host) => host != state.composerEnvironment)
            ? keysOnAnotherHost
            : null);
    if (refusal != null) state.notify(NoticeLevel.error, refusal);
    return refusal == null;
  }

  bool _attachmentsCanSend() {
    if (_attachments.elsewhere(widget.state.composerEnvironment)) {
      widget.state.notify(
        NoticeLevel.error,
        'These files are on another agent host. Remove them to send.',
      );
      return false;
    }
    return _attachments.canSend;
  }

  @override
  void didUpdateWidget(Composer old) {
    super.didUpdateWidget(old);
    if (old.controller != widget.controller) {
      old.controller.removeListener(_offer);
      widget.controller.addListener(_offer);
    }
  }

  void _draftsChanged() {
    final key = widget.state.composerDrafts.key;
    if (key == _draftKey) return;
    _draftKey = key;
    _mentions.reset();
    _stash.close();
    _rebuild();
  }

  @override
  void dispose() {
    widget.controller.removeListener(_offer);
    if (widget.focusNode?.onKeyEvent == _keyEvent) {
      widget.focusNode?.onKeyEvent = null;
    }
    HardwareKeyboard.instance.removeHandler(_intake.watchPaste);
    _mentions.dispose();
    _stash.dispose();
    super.dispose();
    _usage.dispose();
    _next.dispose();
    _ownFocus?.dispose();
  }

  KeyEventResult _keyEvent(FocusNode node, KeyEvent event) {
    final latest = _thread.queued.value.lastOrNull;
    final selection = widget.controller.selection;
    final atStart =
        selection.isValid && selection.isCollapsed && selection.baseOffset == 0;
    final pressed = Keymap.of(context)
        .bindings(Command.editQueued)
        .any(
          (keys) => keys.activator.accepts(event, HardwareKeyboard.instance),
        );
    if (latest == null || !atStart || !pressed) {
      return KeyEventResult.ignored;
    }
    _edit(latest);
    return KeyEventResult.handled;
  }

  BridgePromptSuggestion? get _suggestion =>
      _plainDraft && !widget.state.agents.composing.value
      ? _next.suggestion
      : null;

  void _useSuggestion() {
    final suggestion = _suggestion;
    if (suggestion == null || widget.controller.text.isNotEmpty) return;
    _mentions.write(textAtEnd(suggestion.text));
    widget.focusNode?.requestFocus();
  }

  bool _suggested(KeyEvent event) {
    final suggestion = _suggestion;
    final keyboard = HardwareKeyboard.instance;
    if (event is! KeyDownEvent ||
        suggestion == null ||
        widget.controller.text.isNotEmpty ||
        keyboard.isShiftPressed ||
        keyboard.isAltPressed ||
        keyboard.isMetaPressed ||
        keyboard.isControlPressed) {
      return false;
    }
    if (event.logicalKey == LogicalKeyboardKey.escape) {
      _next.intent.dismissSuggestion(suggestion.run);
      return true;
    }
    if (event.logicalKey != LogicalKeyboardKey.tab &&
        event.logicalKey != LogicalKeyboardKey.arrowRight) {
      return false;
    }
    _useSuggestion();
    return true;
  }

  bool _recall(KeyEvent event) {
    final back = event.logicalKey == LogicalKeyboardKey.arrowUp;
    final keyboard = HardwareKeyboard.instance;
    if (event is KeyUpEvent ||
        !back && event.logicalKey != LogicalKeyboardKey.arrowDown ||
        keyboard.isShiftPressed ||
        keyboard.isAltPressed ||
        keyboard.isMetaPressed ||
        keyboard.isControlPressed ||
        !_attachments.idle ||
        _keys.isNotEmpty ||
        _editing != null ||
        _thread.diff.comments.value.isNotEmpty ||
        widget.state.annotations.value.isNotEmpty ||
        _thread.intent.threads.value.isNotEmpty ||
        !caretOnEdgeLine(widget.focusNode, first: back)) {
      return false;
    }
    final prompt = _history.step(
      _thread.items.value,
      back: back,
      typed: widget.controller.text,
    );
    if (prompt == null) return false;
    _mentions.write(textAtEnd(prompt));
    return true;
  }

  void _toolsChanged() {
    _mentions.forgetCatalog();
    _offer();
  }

  void _offer() {
    if (identical(widget.controller, widget.state.composerDrafts.composer)) {
      _stash.typed();
      _mentions.offer();
    }
  }

  void _usageChanged() {
    if (identical(widget.controller, widget.state.composerDrafts.composer)) {
      _mentions.offer();
    }
  }

  void _sendAnnotated() {
    if (_editing != null) {
      widget.state.notify(NoticeLevel.error, browserAnnotationsWhileEditing);
      return;
    }
    _send(steer: _steers);
  }

  Future<void> _sendAndMoveOn({bool newThread = false}) async {
    final state = widget.state;
    final sent = _thread;
    if (sent.newAgent ||
        state.agents.composing.value ||
        state.agents.open.value != null ||
        state.main != null && (sent.draft || !newThread)) {
      await _send(steer: _steers);
      return;
    }
    if (sent.draft) {
      if (sent.starting.value) return;
      if (sent.models.value != null) {
        await _send(steer: false);
        return;
      }
      final delivered = _send(
        steer: false,
        openFailed: () {
          state.revealThread?.call();
          state.openDraft(sent);
        },
      );
      if (!sent.starting.value) return;
      state.newSession();
      if (!await delivered) return;
      state.notify(
        NoticeLevel.info,
        'Started in background',
        open: () {
          state.revealThread?.call();
          unawaited(
            state.openThread(
              sent.key.thread,
              address: sent.address,
              root: sent.root!,
            ),
          );
        },
      );
      return;
    }
    final moveOn = newThread
        ? () =>
              state.newSession(start: (address: sent.address, root: sent.root))
        : planNextThread(state);
    if (await _send(steer: _steers) &&
        identical(state.thread, sent) &&
        (widget.shown?.call() ?? true)) {
      moveOn();
    }
  }

  void _queue() {
    if (_thread.status.value == RunStatus.idle) {
      unawaited(_sendAndMoveOn());
      return;
    }
    final drafts = widget.state.composerDrafts;
    if (!steerFirst &&
        _editing == null &&
        identical(widget.controller, drafts.composer) &&
        drafts.composer.text.trim().isEmpty &&
        _attachments.idle &&
        _keys.isEmpty &&
        _thread.diff.comments.value.isEmpty &&
        widget.state.annotations.value.isEmpty &&
        _thread.intent.threads.value.isEmpty) {
      _sendQueuedNow();
      return;
    }
    unawaited(_send(steer: !steerFirst));
  }

  Future<bool> _send({required bool steer, VoidCallback? openFailed}) async {
    final drafts = widget.state.composerDrafts;
    if (!identical(widget.controller, drafts.composer) || !_keysCanSend()) {
      return false;
    }
    final typed = drafts.composer.text.trim();
    if (_plainDraft && isUsageLimitsCommand(typed)) {
      final opened = await _usage.open();
      if (!mounted || drafts.composer.text.trim() != typed) return false;
      if (opened == UsageOpen.opened) drafts.replace('');
      if (opened != UsageOpen.notOffered) return false;
    }
    if (_plainDraft && _next.offersClear && isClearCommand(typed)) {
      drafts.replace('');
      _next.intent.startFresh();
      return false;
    }
    final aside = asidePrompt(typed);
    if (aside != null && _editing != null) {
      widget.state.notify(NoticeLevel.warning, queuedStaysHere);
      return false;
    }
    if (aside != null && _thread.sideChatRefusal != null ||
        aside == '' && _nothingAttached) {
      if (await _thread.startSideChat() &&
          drafts.composer.text.trim() == typed) {
        drafts.replace('');
      }
      return false;
    }
    final files = _attachments.ready;
    final reviews = _thread.diff.comments.value;
    final annotations = widget.state.annotations.value;
    final threads = _thread.intent.threads.value;
    final issued = _thread.issue.value != null;
    if ((typed.isEmpty &&
            (_editing == null
                ? files.isEmpty &&
                      reviews.isEmpty &&
                      annotations.isEmpty &&
                      threads.isEmpty &&
                      !issued
                : !_holdsFiles(_editing))) ||
        !_attachmentsCanSend()) {
      return false;
    }
    if (_editing == null &&
        _waitingApprovals.isEmpty &&
        files.isEmpty &&
        reviews.isEmpty &&
        annotations.isEmpty &&
        threads.isEmpty &&
        isForkCommand(typed)) {
      forkLatest(widget.state, clear: () => drafts.replace(''));
      return false;
    }
    final editing = _editing;
    final said = aside ?? typed;
    final prompt = said.isEmpty && !issued ? attachmentOnlyPrompt : said;
    final text = editing == null ? drafts.withReply(prompt) : prompt;
    final from = _attachments;
    final mention = widget.state.agents.isMention(_thread, text);
    final here = aside == null && !mention;
    final fresh = here && _next.startsFresh;
    final compact = here && editing == null && _next.compacts(typed);
    final taken = drafts.takeSent(withReply: editing == null);
    if (_edited != null) setState(() => _edited = null);
    if (editing != null) {
      unawaited(_thread.editQueued(editing, text));
      return false;
    }
    if (aside == null && (steer || _thread.status.value == RunStatus.idle)) {
      widget.state.scrollChatToEnd.value++;
    }
    return _deliver(
      _thread,
      (
        text: text,
        attachments: files,
        reviewComments: reviews,
        previewAnnotations: annotations,
        threads: threads,
      ),
      aside: aside != null,
      steer: steer && !fresh,
      fresh: fresh,
      compact: compact,
      decline: _waitingApprovals,
      taken: taken,
      from: from,
      openFailed: openFailed,
    );
  }

  bool _holdsFiles(BridgeTurn? turn) => turn?.queued?.files.isNotEmpty ?? false;

  void _keepReviews(
    ThreadSession thread,
    List<BridgeReviewComment> comments, {
    BridgeReviewComment? removing,
    List<BridgeReviewComment> sent = const [],
  }) {
    thread.diff.comments.value = [
      for (final comment in comments)
        if (!identical(comment, removing) &&
            !sent.any((gone) => identical(gone, comment)))
          comment,
    ];
  }

  Future<bool> _deliver(
    ThreadSession owner,
    SideMessage message, {
    required bool aside,
    required bool steer,
    required bool fresh,
    required bool compact,
    List<BridgeRequest> decline = const [],
    required TakenDraft taken,
    required ComposerAttachments from,
    VoidCallback? openFailed,
  }) async {
    final (
      :text,
      :attachments,
      :reviewComments,
      :previewAnnotations,
      :threads,
    ) = message;
    final typedIn = taken.key == draftOfThread(owner.key);
    final keptHistory = owner.intent.keepHistory;
    if (fresh) owner.intent.keepSession();
    if (!aside) owner.intent.keepHistory = false;
    final restoreAnnotations = owner.takeAnnotations(previewAnnotations);
    _keepReviews(owner, owner.diff.comments.value, sent: reviewComments);
    owner.intent.threads.value = const [];
    from.hold(attachments);
    setState(() => _submitting++);
    final sent = aside
        ? await owner.startSideChat(message: message)
        : await owner.send(
            text,
            steer: steer,
            attachments: attachments,
            reviewComments: reviewComments,
            previewAnnotations: previewAnnotations,
            threads: threads,
            decline: decline,
            fresh: fresh,
            compact: compact,
            openFailed: openFailed,
          );
    _submitting--;
    if (mounted) setState(() {});
    from.release(attachments, delivered: sent);
    if (sent) {
      if (!aside) _usage.clearFor(owner);
      return !aside;
    }
    owner.intent.threads.value = [
      ...threads,
      for (final added in owner.intent.threads.value)
        if (!threads.any((thread) => thread.thread == added.thread)) added,
    ];
    if (reviewComments.isNotEmpty) {
      owner.diff.comments.value = [
        ...reviewComments,
        ...owner.diff.comments.value,
      ];
    }
    restoreAnnotations();
    if (fresh) owner.intent.startFresh();
    if (keptHistory) owner.intent.keepHistory = true;
    widget.state.composerDrafts.giveBack(
      taken,
      typedIn ? draftOfThread(owner.key) : taken.key,
    );
    return false;
  }

  void _sendQueuedNow() {
    final first = _thread.queued.value.firstOrNull;
    if (first != null) unawaited(_thread.sendQueuedNow(first));
  }

  Future<void> _stashEdited(BridgeTurn turn) async {
    final stashed = await _stash.stashQueued(turn);
    if (stashed && mounted && _edited?.turn == turn.number) {
      setState(() => _edited = null);
    }
  }

  void _edit(BridgeTurn turn) {
    setState(() => _edited = (thread: _thread, turn: turn.number));
    writeText(widget.controller, textAtEnd(queuedPrompt(turn)));
    widget.focusNode?.requestFocus();
  }

  Widget _secureButton() => SecureKeysButton(
    keys: _keys,
    draft: widget.controller.text,
    onSecure: () {
      widget.focusNode?.requestFocus();
      unawaited(_thread.secureKeys(_keys));
    },
  );

  bool get _sendsToAgents =>
      _editing == null && widget.state.composerDrafts.reply == null;

  Widget _chip(PromptChip chip, String source, {required bool leads}) {
    final state = widget.state;
    switch (chip.kind) {
      case PromptChipKind.key:
        return SecuredKeyChip(chip.value);
      case PromptChipKind.citation:
        final controller = widget.controller as CitationText;
        return LineSolid(
          child: controller.chipOf(
            assistantCitationsIn(source).first.citation,
            (context) => _endOf(context, source),
          ),
        );
      case PromptChipKind.skill:
        return MentionChip.skill(
          chip.value,
          tip: _mentions.skills[chip.value] ?? '',
        );
      case PromptChipKind.file:
        final path = chip.value;
        final agent = leads && _sendsToAgents
            ? state.agents.addressed(_thread, '$source ')
            : null;
        if (agent != null) {
          return MentionChip.agent(
            agent.title,
            icon: AgentIcon(title: agent.title, icon: agent.agent.icon),
          );
        }
        final open = widget.openFile;
        return MentionChip.file(
          path,
          onOpen: open == null ? null : () => open(path),
        );
    }
  }

  int _endOf(BuildContext chip, String source) {
    final at = LineFieldState.lineOf(chip);
    final from = at == null ? 0 : at.field.lines.startOf(at.line);
    return widget.controller.text.indexOf(source, from) + source.length;
  }

  Widget _field(String hint) {
    final ws = context.ws;
    final font = context.look.used(LookFont.prompt);
    final style = TextStyle(
      fontFamily: font.family.isEmpty ? null : font.family,
      fontSize: font.size,
      height: WsMetrics.lhComposer / WsMetrics.fsUi,
      color: ws.text,
    );
    if (_rich) {
      final skills = _mentions.skills;
      return KeyedSubtree(
        key: const Key('composer'),
        child: RichField(
          key: _richField,
          controller: widget.controller,
          focusNode: widget.focusNode ?? (_ownFocus ??= FocusNode()),
          keys: _pastedKeys,
          history: widget.state.composerDrafts.history,
          chip: _chip,
          chipsFrom: (
            skills,
            widget.state.agents.list.value,
            _thread.session?.id,
            _sendsToAgents,
          ),
          isSkill: skills.containsKey,
          style: style,
          hint: hint,
          minLines: 2,
        ),
      );
    }
    return Actions(
      actions: _pastedKeys.actions,
      child: TextField(
        key: const Key('composer'),
        controller: widget.controller,
        focusNode: widget.focusNode,
        inputFormatters: [_pastedKeys],
        minLines: 2,
        maxLines: null,
        style: style,
        decoration: InputDecoration.collapsed(
          hintText: hint,
          hintStyle: TextStyle(color: ws.textPlaceholder),
        ),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final state = widget.state;
    final controller = widget.controller;
    final keys = Keymap.of(context);
    Widget card(bool tide, {required bool narrow}) => DragTarget<FileMention>(
      onWillAcceptWithDetails: (_) => !state.agents.earlier,
      onAcceptWithDetails: (details) {
        final text = withMention(controller.text, details.data.text);
        writeText(controller, textAtEnd(text));
      },
      builder: (context, hovering, _) => InputCard(
        ring: hovering.isEmpty ? null : ws.accent,
        rim: tide ? GlassRim.tide : GlassRim.neutral,
        composer: true,
        padding: const EdgeInsets.fromLTRB(
          WsMetrics.space4,
          10,
          WsMetrics.space2,
          WsMetrics.space2,
        ),
        child: ListenableBuilder(
          listenable: Listenable.merge([
            _thread.status,
            _thread.items,
            _thread.queued,
            _thread.turns,
            _thread.request,
            state.agents.open,
            state.annotations,
            _thread.intent.threads,
            _thread.diff.comments,
            _thread.starting,
            _thread.openFailed,
            _thread.issue,
            state.startRoot,
            controller,
            _attachments,
            _keys,
            _next,
          ]),
          builder: (context, _) {
            if (state.agents.earlier) {
              return Row(
                children: [
                  Expanded(
                    child: Text(
                      'An earlier thread of ${state.agents.open.value?.title}. '
                      'It stays as it was.',
                      style: TextStyle(color: ws.textMuted),
                    ),
                  ),
                  GhostButton(
                    label: 'Open current thread',
                    onPressed: () =>
                        unawaited(state.agents.show(state.agents.open.value!)),
                  ),
                ],
              );
            }
            final busy = _thread.status.value != RunStatus.idle;
            final attaching =
                _thread.session == null &&
                (_thread.starting.value || !_thread.draft);
            final editing = _editing;
            final sendable =
                (controller.text.trim().isNotEmpty ||
                    (editing == null
                        ? _attachments.ready.isNotEmpty ||
                              _thread.diff.comments.value.isNotEmpty ||
                              state.annotations.value.isNotEmpty ||
                              _thread.intent.threads.value.isNotEmpty ||
                              _thread.issue.value != null
                        : _holdsFiles(editing))) &&
                _attachments.canSend &&
                _keys.isEmpty &&
                !attaching;
            final submitting = !sendable && _submitting > 0;
            final blocked = _keys.isNotEmpty
                ? _keys.sendRefusal(controller.text)!
                : _attachments.uploading
                ? 'Wait for the uploads to finish'
                : _attachments.failed
                ? 'Retry or remove the failed uploads to send'
                : _thread.starting.value
                ? 'Sending when ready'
                : _thread.openFailed.value
                ? openFailure
                : attaching
                ? 'Loading the thread…'
                : submitting
                ? 'Submitting message'
                : 'Type a message first';
            final pending = _thread.request.value;
            final approval = pending?.approval;
            final approving = approval != null;
            final queued = _thread.queued.value;
            final suggestion = controller.text.isEmpty ? _suggestion : null;
            final cold = editing == null ? _next.coldTokens : null;
            return Column(
              mainAxisSize: MainAxisSize.min,
              children: [
                if (queued.isNotEmpty)
                  Padding(
                    padding: const EdgeInsets.only(bottom: WsMetrics.space2),
                    child: ComposerQueue(
                      state: state,
                      turns: queued,
                      editing: editing,
                      onEdit: _edit,
                      onCancelEdit: () => setState(() => _edited = null),
                    ),
                  ),
                if (pending != null && approval != null)
                  Padding(
                    padding: const EdgeInsets.only(bottom: WsMetrics.space2),
                    child: ApprovalRow(
                      key: ValueKey(pending.id),
                      state: widget.state,
                      thread: _thread,
                      request: pending,
                      approval: approval,
                    ),
                  ),
                Flexible(
                  child: Column(
                    mainAxisSize: MainAxisSize.min,
                    children: [
                      if (editing == null)
                        ConstrainedBox(
                          constraints: BoxConstraints(
                            maxHeight: actionAreaHeight / 2,
                          ),
                          child: SingleChildScrollView(
                            child: Column(
                              children: [
                                StartIssueChip(thread: _thread),
                                _Chips(
                                  items: _thread.diff.comments,
                                  label: reviewCommentLabel,
                                  removeTooltip: 'Remove review comment',
                                  maxWidth: double.infinity,
                                  onRemove: (comment) => _keepReviews(
                                    _thread,
                                    _thread.diff.comments.value,
                                    removing: comment,
                                  ),
                                ),
                                _Chips(
                                  items: state.annotations,
                                  label: browserAnnotationLabel,
                                  removeTooltip: 'Remove annotation',
                                  onRemove: _thread.removeAnnotation,
                                ),
                                _Chips(
                                  items: _thread.intent.threads,
                                  label: (thread) => thread.title,
                                  removeTooltip: 'Remove side chat',
                                  onRemove: (thread) =>
                                      _thread.intent.threads.value = [
                                        for (final added
                                            in _thread.intent.threads.value)
                                          if (!identical(added, thread)) added,
                                      ],
                                ),
                                AttachmentStrip(attachments: _attachments),
                              ],
                            ),
                          ),
                        ),
                      Flexible(
                        child: CallbackShortcuts(
                          bindings: keys.bind({
                            Command.send: () => _send(steer: _steers),
                            Command.queue: _queue,
                            Command.stash: () => unawaited(
                              editing == null
                                  ? _stash.stash()
                                  : _stashEdited(editing),
                            ),
                            Command.steerQueued: _sendQueuedNow,
                            Command.sendInNewThread: () =>
                                unawaited(_sendAndMoveOn(newThread: true)),
                            if (state.main != null)
                              for (final MapEntry(key: command, value: menu)
                                  in composerMenuCommands.entries)
                                command: () =>
                                    _menus.toggle(menu, context, state),
                            if (busy)
                              Command.stop: () =>
                                  _primary.currentState?.requestStop(),
                          }),
                          child: Focus(
                            canRequestFocus: false,
                            skipTraversal: true,
                            onKeyEvent: (node, event) =>
                                _pastedKeys.pastesPlain(
                                      event,
                                      widget.focusNode,
                                    ) ||
                                    _stash.key(event) ==
                                        KeyEventResult.handled ||
                                    _mentions.key(event) ==
                                        KeyEventResult.handled ||
                                    _suggested(event) ||
                                    _recall(event) ||
                                    (_rich &&
                                        (_richField.currentState?.key(event) ??
                                            false))
                                ? KeyEventResult.handled
                                : event is KeyRepeatEvent &&
                                      [
                                            Command.send,
                                            Command.queue,
                                            Command.stash,
                                            Command.stop,
                                          ]
                                          .expand(keys.bindings)
                                          .any(
                                            (held) => held.repeating.accepts(
                                              event,
                                              HardwareKeyboard.instance,
                                            ),
                                          )
                                ? KeyEventResult.handled
                                : KeyEventResult.ignored,
                            child: Row(
                              crossAxisAlignment: CrossAxisAlignment.start,
                              children: [
                                Expanded(
                                  child: AnchoredMenu(
                                    controller: _mentions.menu,
                                    height: MentionMenu.heightFor(
                                      _mentions.choices,
                                    ),
                                    menu: (context) => MentionMenu(
                                      choices: _mentions.choices,
                                      chosen: _mentions.chosen,
                                      onChoose: _mentions.take,
                                      onHover: _mentions.choose,
                                    ),
                                    child: composingField(
                                      controller,
                                      ConstrainedBox(
                                        constraints: const BoxConstraints(
                                          maxHeight: composerFieldMaxHeight,
                                        ),
                                        child: _field(
                                          approving
                                              ? 'Send a message to decline and redirect the agent'
                                              : state.agents.composing.value
                                              ? 'Describe the agent’s job…'
                                              : suggestion != null
                                              ? suggestion.text
                                              : tide
                                              ? 'Ask Tide. @ mention, / commands'
                                              : 'Ask anything. @ files, \$ skills, / commands',
                                        ),
                                      ),
                                    ),
                                  ),
                                ),
                                if (suggestion != null)
                                  SuggestionHint(onUse: _useSuggestion),
                              ],
                            ),
                          ),
                        ),
                      ),
                    ],
                  ),
                ),
                if (_keys.isNotEmpty)
                  Container(
                    constraints: const BoxConstraints(
                      maxHeight: actionAreaHeight / 2,
                    ),
                    padding: const EdgeInsets.symmetric(
                      vertical: WsMetrics.space2,
                    ),
                    child: SingleChildScrollView(
                      child: PastedKeyChips(
                        keys: _keys,
                        draft: controller.text,
                        onDraft: (text) => _mentions.write(textAtEnd(text)),
                        field: widget.focusNode,
                        last: narrow ? _secureButton() : null,
                      ),
                    ),
                  ),
                Row(
                  children: [
                    AttachButton(intake: _intake),
                    if (_keys.isNotEmpty && !narrow) ...[
                      const SizedBox(width: WsMetrics.space2),
                      _secureButton(),
                    ],
                    const SizedBox(width: WsMetrics.space2),
                    Expanded(
                      child: ComposerChips(state: state, menus: _menus),
                    ),
                    const SizedBox(width: WsMetrics.space3),
                    if (cold != null) ...[
                      CompactToggle(
                        intent: _next.intent,
                        tokens: cold,
                        narrow: narrow,
                      ),
                      const SizedBox(width: WsMetrics.space2),
                    ],
                    PrimaryAction(
                      key: _primary,
                      thread: _thread,
                      running: busy,
                      turn: _thread.turns.value
                          .where(
                            (turn) => turn.status == BridgeTurnStatus.running,
                          )
                          .firstOrNull
                          ?.number,
                      sendable: sendable,
                      editing: editing != null,
                      sending: _thread.starting.value || submitting,
                      steerFirst: steerFirst,
                      blocked: blocked,
                      compacts: cold != null && _next.compacts(controller.text)
                          ? 'Summarize ${formatTokens(cold)} tokens of history, '
                                'then send'
                          : null,
                      onSend: _send,
                      onStop: () => unawaited(_thread.stop()),
                    ),
                  ],
                ),
              ],
            );
          },
        ),
      ),
    );
    return LayoutBuilder(
      builder: (context, space) => Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          AnchoredMenu(
            controller: _stash.menu,
            above: true,
            end: true,
            onTapOutside: (_) => _stash.close(),
            menu: (context) => StashMenu(stash: _stash, now: state.clock()),
            child: StashBadge(
              stash: _stash,
              onTap: () {
                widget.focusNode?.requestFocus();
                _stash.toggle();
              },
            ),
          ),
          UsageLimitsBanner(
            panel: _usage,
            room: space.maxHeight - actionAreaHeight,
          ),
          FreshSessionBanner(next: _next),
          Flexible(
            child: ValueListenableBuilder(
              valueListenable: _thread.sessionBuiltIn,
              builder: (context, opened, _) => card(
                opened || _thread.builtIn,
                narrow: space.maxWidth < _narrowComposer,
              ),
            ),
          ),
          ListenableBuilder(
            listenable: _thread.items,
            builder: (context, _) => _thread.items.value.isEmpty
                ? Padding(
                    padding: const EdgeInsets.only(top: WsMetrics.space2),
                    child: StartStrip(state: state, menus: _menus),
                  )
                : const SizedBox.shrink(),
          ),
        ],
      ),
    );
  }
}

class _Chips<T extends Object> extends StatelessWidget {
  const _Chips({
    required this.items,
    required this.label,
    required this.removeTooltip,
    required this.onRemove,
    this.maxWidth = 240,
  });

  final ValueListenable<List<T>> items;
  final String Function(T item) label;
  final String removeTooltip;
  final ValueChanged<T> onRemove;
  final double maxWidth;

  @override
  Widget build(BuildContext context) => ValueListenableBuilder(
    valueListenable: items,
    builder: (context, shown, _) => shown.isEmpty
        ? const SizedBox.shrink()
        : Padding(
            padding: const EdgeInsets.only(bottom: WsMetrics.space2),
            child: ChipRow(
              items: shown,
              label: label,
              removeTooltip: removeTooltip,
              maxWidth: maxWidth,
              onRemove: onRemove,
            ),
          ),
  );
}
