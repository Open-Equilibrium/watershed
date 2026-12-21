import 'dart:async';
import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../browser/browser_pick.dart';
import '../controls.dart';
import '../diff/review_comments.dart';
import '../listening.dart';
import '../menu.dart';
import '../rust/api/attachments.dart';
import '../rust/api/events.dart';
import '../rust/api/session.dart';
import '../rust/api/thread.dart';
import '../session/assistant_citation.dart';
import '../session/composer_drafts.dart';
import '../session/session_state.dart';
import '../shortcuts/keymap.dart';
import '../text.dart';
import '../theme/glass.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/media_block.dart';
import '../workspace/paste.dart';
import '../workspace/workspace_state.dart' show SourcePlatform;
import 'approval_card.dart';
import 'attachment_strip.dart';
import 'chat_settings.dart';
import 'citation_text.dart';
import 'composer_attachments.dart';
import 'composer_commands.dart';
import 'composer_queue.dart';
import 'composer_stash.dart';
import 'files_panel.dart';
import 'issue_picker.dart';
import 'mention_menu.dart';
import 'mention_offers.dart';
import 'next_thread.dart';
import 'primary_action.dart';
import 'prompt_history.dart';
import 'start_page.dart';

const double actionAreaHeight = 150;

const double composerFieldMaxHeight = 208;

const browserAnnotationsWhileEditing =
    'Finish editing the queued message before sending a Browser annotation.';

class Composer extends StatefulWidget {
  const Composer({
    super.key,
    required this.state,
    required this.controller,
    this.focusNode,
    this.chatSettings,
  });

  final SessionState state;
  final TextEditingController controller;
  final FocusNode? focusNode;

  final ChatSettingsController? chatSettings;

  @override
  State<Composer> createState() => _ComposerState();
}

class _ComposerState extends State<Composer> with Listening {
  late final ThreadSession _thread;
  BridgeTurn? _editing;
  final _primary = GlobalKey<PrimaryActionState>();
  var _submitting = 0;
  final _menus = ComposerMenus();
  late final _mentions = MentionOffers(
    widget.state,
    onModel: () => _menus.model.currentState?.show(),
  );
  late final _stash = ComposerStash(widget.state, write: _mentions.write);
  final _history = PromptHistory();
  late DraftKey _draftKey;
  ComposerAttachments get _attachments =>
      widget.state.composerDrafts.attachments;

  List<BridgeRequest> get _waitingApprovals => [
    for (final request in _thread.requests.value)
      if (request.approval != null) request,
  ];

  bool get steerFirst =>
      _waitingApprovals.isNotEmpty ||
      (widget.chatSettings?.value.followUp ?? FollowUp.steer) == FollowUp.steer;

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
    listen(widget.state.agents.list, _offer);
    listen(widget.state.toolsChanged, _toolsChanged);
    listen(widget.state.annotationSend, _sendAnnotated);
    listen(widget.state.attachPaths, _attachRequested);
    listen(widget.state.lastCitation, _citeAdded);
    listen(widget.state.composerMenu, _toggleMenu);
    widget.focusNode?.onKeyEvent = _keyEvent;
    HardwareKeyboard.instance.addHandler(_watchPaste);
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

  bool get _onThisComputer => widget.state.viewAddress == null;

  void _mentionFolders(List<String> folders) {
    if (folders.isEmpty) return;
    if (!_onThisComputer) {
      widget.state.notify(
        NoticeLevel.error,
        'Folders can only be referenced on a server running on this computer',
      );
      return;
    }
    for (final folder in folders) {
      final value = widget.controller.value;
      final caret = value.selection.isValid
          ? value.selection.start
          : value.text.length;
      final apart = caret == 0 || value.text[caret - 1].trim().isEmpty;
      _insert('${apart ? '' : ' '}${fileMention(folder)} ');
    }
  }

  Future<void> _pickFolder() async {
    final drafts = widget.state.composerDrafts;
    final key = drafts.key;
    final String? folder;
    try {
      folder = await SourcePlatform.pickFolder();
    } on Object {
      widget.state.notify(NoticeLevel.error, 'Couldn’t open the folder picker');
      return;
    }
    if (mounted && folder != null && drafts.key == key) {
      _mentionFolders([folder]);
    }
  }

  bool _watchPaste(KeyEvent event) {
    if (event is KeyDownEvent &&
        isPaste(event) &&
        (widget.focusNode?.hasFocus ?? false)) {
      unawaited(_pasteFiles());
    }
    return false;
  }

  Future<void> _pasteFiles() => _addFiles(_clipboardFiles());

  Future<List<MediaSource>> _clipboardFiles() async {
    final Pasted pasted;
    try {
      pasted = await readClipboard();
    } on Object {
      return const [];
    }
    return [
      if (pasted.image case final image?)
        MediaSource.bytes('Pasted image.png', image),
      for (final path in _withoutFolders(pasted.files)) await _fileSource(path),
    ];
  }

  Future<void> _pickFiles() => _addFiles(MediaPlatform.pickFiles());

  void _attachRequested() {
    final paths = widget.state.attachPaths.value;
    if (paths.isEmpty) return;
    widget.state.attachPaths.value = const [];
    final files = _withoutFolders(paths);
    if (files.isNotEmpty) {
      unawaited(_addFiles(Future.wait(files.map(_fileSource))));
    }
  }

  List<String> _withoutFolders(List<String> paths) {
    _mentionFolders(paths.where(FileSystemEntity.isDirectorySync).toList());
    return [
      for (final path in paths)
        if (!FileSystemEntity.isDirectorySync(path)) path,
    ];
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

  Future<void> _addFiles(Future<List<MediaSource>> sources) async {
    final refused = await _attachments.add(
      sources,
      widget.state.composerEnvironment,
    );
    for (final reason in refused) {
      widget.state.notify(NoticeLevel.error, reason);
    }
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
    _history.reset();
    _rebuild();
  }

  @override
  void dispose() {
    widget.controller.removeListener(_offer);
    if (widget.focusNode?.onKeyEvent == _keyEvent) {
      widget.focusNode?.onKeyEvent = null;
    }
    HardwareKeyboard.instance.removeHandler(_watchPaste);
    _mentions.dispose();
    _stash.dispose();
    super.dispose();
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
        _editing != null ||
        _thread.diff.comments.value.isNotEmpty ||
        widget.state.annotations.value.isNotEmpty ||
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
    _mentions.forget();
    _offer();
  }

  void _offer() {
    if (identical(widget.controller, widget.state.composerDrafts.composer)) {
      _stash.typed();
      _mentions.offer();
    }
  }

  void _sendAnnotated() {
    if (_editing != null) {
      widget.state.notify(NoticeLevel.error, browserAnnotationsWhileEditing);
      return;
    }
    _send(steer: _thread.status.value != RunStatus.idle && steerFirst);
  }

  Future<void> _sendAndMoveOn() async {
    final state = widget.state;
    final sent = _thread;
    if (sent.newAgent ||
        state.agents.composing.value ||
        state.agents.open.value != null) {
      await _send(steer: false);
      return;
    }
    if (sent.draft) {
      if (sent.starting.value) return;
      final delivered = _send(
        steer: false,
        openFailed: () => state.openDraft(sent),
      );
      if (!sent.starting.value) return;
      state.newSession();
      if (!await delivered) return;
      state.notify(
        NoticeLevel.info,
        'Started in background',
        open: () => unawaited(
          state.openThread(
            sent.key.thread,
            address: sent.address,
            root: sent.root!,
          ),
        ),
      );
      return;
    }
    final moveOn = planNextThread(state);
    if (await _send(steer: false) && identical(state.thread, sent)) moveOn();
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
        _thread.diff.comments.value.isEmpty &&
        widget.state.annotations.value.isEmpty) {
      _sendQueuedNow();
      return;
    }
    unawaited(_send(steer: !steerFirst));
  }

  Future<bool> _send({required bool steer, VoidCallback? openFailed}) async {
    final drafts = widget.state.composerDrafts;
    if (!identical(widget.controller, drafts.composer)) return false;
    final typed = drafts.composer.text.trim();
    final files = _attachments.ready;
    final reviews = _thread.diff.comments.value;
    final annotations = widget.state.annotations.value;
    final issued = _thread.issue.value != null;
    if ((typed.isEmpty &&
            files.isEmpty &&
            reviews.isEmpty &&
            annotations.isEmpty &&
            !issued) ||
        !_attachmentsCanSend()) {
      return false;
    }
    if (_editing == null &&
        _waitingApprovals.isEmpty &&
        files.isEmpty &&
        reviews.isEmpty &&
        annotations.isEmpty &&
        isForkCommand(typed)) {
      forkLatest(widget.state, clear: () => drafts.replace(''));
      return false;
    }
    final text = typed.isEmpty && !issued ? attachmentOnlyPrompt : typed;
    final from = _attachments;
    final taken = drafts.takeSent();
    final target = _editing;
    final editing = _thread.queued.value
        .where((turn) => turn.number == target?.number)
        .firstOrNull;
    if (target != null) setState(() => _editing = null);
    if (editing != null) {
      unawaited(_thread.editQueued(editing, text));
      return false;
    }
    if (steer || _thread.status.value == RunStatus.idle) {
      widget.state.scrollChatToEnd.value++;
    }
    return _deliver(
      _thread,
      text,
      steer: steer,
      decline: _waitingApprovals,
      taken: taken,
      from: from,
      attachments: files,
      reviewComments: reviews,
      previewAnnotations: annotations,
      openFailed: openFailed,
    );
  }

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
    String text, {
    required bool steer,
    List<BridgeRequest> decline = const [],
    required ({DraftKey key, String text}) taken,
    required ComposerAttachments from,
    List<BridgeAttachment> attachments = const [],
    List<BridgeReviewComment> reviewComments = const [],
    List<BridgePreviewAnnotation> previewAnnotations = const [],
    VoidCallback? openFailed,
  }) async {
    final typedIn = taken.key == draftOfThread(owner.key);
    final restoreAnnotations = owner.takeAnnotations(previewAnnotations);
    _keepReviews(owner, owner.diff.comments.value, sent: reviewComments);
    setState(() => _submitting++);
    final sent = await owner.send(
      text,
      steer: steer,
      attachments: attachments,
      reviewComments: reviewComments,
      previewAnnotations: previewAnnotations,
      decline: decline,
      openFailed: openFailed,
    );
    _submitting--;
    if (mounted) setState(() {});
    if (sent) {
      from.forget(attachments);
      return true;
    }
    if (reviewComments.isNotEmpty) {
      owner.diff.comments.value = [
        ...reviewComments,
        ...owner.diff.comments.value,
      ];
    }
    restoreAnnotations();
    widget.state.composerDrafts.merge(
      typedIn ? draftOfThread(owner.key) : taken.key,
      taken.text,
    );
    return false;
  }

  void _sendInNewThread(SessionState state) {
    if (_thread.draft) {
      unawaited(_sendAndMoveOn());
      return;
    }
    final drafts = state.composerDrafts;
    final typed = drafts.composer.text.trim();
    final files = _attachments.ready;
    final root = _thread.root;
    if ((typed.isEmpty && files.isEmpty) ||
        !_attachments.canSend ||
        _attachments.elsewhere(state.composerEnvironment) ||
        _thread.session == null ||
        root == null) {
      return;
    }
    final text = typed.isEmpty ? attachmentOnlyPrompt : typed;
    final from = _attachments;
    final taken = drafts.takeSent();
    state.newSession(start: (address: _thread.address, root: root));
    unawaited(
      _deliver(
        state.thread,
        text,
        steer: false,
        taken: taken,
        from: from,
        attachments: files,
      ),
    );
  }

  void _sendQueuedNow() {
    final first = _thread.queued.value.firstOrNull;
    if (first != null) unawaited(_thread.sendQueuedNow(first));
  }

  void _edit(BridgeTurn turn) {
    setState(() => _editing = turn);
    replaceDraft(widget.controller, textAtEnd(turn.prompt));
    widget.focusNode?.requestFocus();
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final state = widget.state;
    final controller = widget.controller;
    final keys = Keymap.of(context);
    Widget card(bool tide) => DragTarget<FileMention>(
      onWillAcceptWithDetails: (_) => !state.agents.earlier,
      onAcceptWithDetails: (details) {
        final text = withMention(controller.text, details.data.text);
        replaceDraft(controller, textAtEnd(text));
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
            _thread.diff.comments,
            _thread.starting,
            _thread.openFailed,
            _thread.issue,
            state.startRoot,
            controller,
            _attachments,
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
            final sendable =
                (controller.text.trim().isNotEmpty ||
                    _attachments.ready.isNotEmpty ||
                    _thread.diff.comments.value.isNotEmpty ||
                    state.annotations.value.isNotEmpty ||
                    _thread.issue.value != null) &&
                _attachments.canSend &&
                !attaching;
            final submitting = !sendable && _submitting > 0;
            final blocked = _attachments.uploading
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
            final editing = queued
                .where((turn) => turn.number == _editing?.number)
                .firstOrNull;
            return Column(
              mainAxisSize: MainAxisSize.min,
              children: [
                if (queued.isNotEmpty)
                  Padding(
                    padding: const EdgeInsets.only(bottom: WsMetrics.space2),
                    child: ComposerQueue(
                      thread: _thread,
                      turns: queued,
                      editing: editing,
                      onEdit: _edit,
                      onCancelEdit: () => setState(() => _editing = null),
                    ),
                  ),
                if (pending != null && approval != null)
                  Padding(
                    padding: const EdgeInsets.only(bottom: WsMetrics.space2),
                    child: ApprovalRow(
                      key: ValueKey(pending.id),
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
                                AttachmentStrip(attachments: _attachments),
                              ],
                            ),
                          ),
                        ),
                      Flexible(
                        child: CallbackShortcuts(
                          bindings: keys.bind({
                            Command.send: () =>
                                _send(steer: busy && steerFirst),
                            Command.queue: _queue,
                            Command.stash: () {
                              if (_editing == null) unawaited(_stash.stash());
                            },
                            Command.steerQueued: _sendQueuedNow,
                            Command.sendInNewThread: () =>
                                _sendInNewThread(state),
                            if (busy)
                              Command.stop: () =>
                                  _primary.currentState?.requestStop(),
                          }),
                          child: Focus(
                            canRequestFocus: false,
                            skipTraversal: true,
                            onKeyEvent: (node, event) =>
                                _stash.key(event) == KeyEventResult.handled ||
                                    _mentions.key(event) ==
                                        KeyEventResult.handled ||
                                    _recall(event)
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
                            child: AnchoredMenu(
                              controller: _mentions.menu,
                              height: MentionMenu.heightFor(_mentions.choices),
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
                                  child: TextField(
                                    key: const Key('composer'),
                                    controller: controller,
                                    focusNode: widget.focusNode,
                                    minLines: 2,
                                    maxLines: null,
                                    style: TextStyle(
                                      fontSize: WsMetrics.fsUi,
                                      height:
                                          WsMetrics.lhComposer / WsMetrics.fsUi,
                                      color: ws.text,
                                    ),
                                    decoration: InputDecoration.collapsed(
                                      hintText: approving
                                          ? 'Send a message to decline and redirect the agent'
                                          : state.agents.composing.value
                                          ? 'Describe the agent’s job…'
                                          : tide
                                          ? 'Ask Tide. @ mention, / commands'
                                          : 'Ask anything. @ files, \$ skills, / commands',
                                      hintStyle: TextStyle(
                                        color: ws.textPlaceholder,
                                      ),
                                    ),
                                  ),
                                ),
                              ),
                            ),
                          ),
                        ),
                      ),
                    ],
                  ),
                ),
                Row(
                  children: [
                    if (_onThisComputer)
                      MenuButton<VoidCallback>(
                        icon: LucideIcons.paperclip,
                        tooltip: 'Attach files or a folder',
                        above: true,
                        onSelected: (pick) => pick(),
                        entries: (choose) => [
                          MenuRow(
                            label: 'Files…',
                            icon: LucideIcons.file,
                            onTap: () => choose(() => unawaited(_pickFiles())),
                          ),
                          MenuRow(
                            label: 'Folder…',
                            icon: LucideIcons.folder,
                            onTap: () => choose(() => unawaited(_pickFolder())),
                          ),
                        ],
                      )
                    else
                      LiquidIconButton(
                        icon: LucideIcons.paperclip,
                        tooltip: 'Attach files',
                        onPressed: () => unawaited(_pickFiles()),
                      ),
                    const SizedBox(width: WsMetrics.space2),
                    Expanded(
                      child: ComposerChips(state: state, menus: _menus),
                    ),
                    const SizedBox(width: WsMetrics.space3),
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
    return Column(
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
        Flexible(
          child: ValueListenableBuilder(
            valueListenable: _thread.sessionBuiltIn,
            builder: (context, opened, _) => card(opened || _thread.builtIn),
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
    );
  }
}

Future<MediaSource> _fileSource(String path) async => MediaSource.file(
  path.split(RegExp(r'[/\\]')).last,
  path,
  await MediaPlatform.fileSize(path),
);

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
