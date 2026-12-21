import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';

import 'package:desktop_drop/desktop_drop.dart';

import '../controls.dart';
import 'chat_settings.dart';
import 'citation_text.dart';
import '../diff/review_comments.dart';
import '../browser/browser_pick.dart';
import '../text.dart';
import '../menu.dart';
import '../rust/api/attachments.dart';
import '../rust/api/events.dart';
import '../rust/api/session.dart';
import '../rust/api/thread.dart';
import '../session/assistant_citation.dart';
import '../session/composer_drafts.dart';
import '../session/session_state.dart';
import '../shortcuts/keymap.dart';
import '../theme/glass.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/media_block.dart';
import '../workspace/paste.dart';
import 'approval_card.dart';
import 'attachment_strip.dart';
import 'composer_attachments.dart';
import 'files_panel.dart';
import 'issue_picker.dart';
import 'mention_menu.dart';
import 'handoff_notice.dart';
import 'handoff_dialog.dart';
import 'primary_action.dart';
import 'question_card.dart';
import 'start_page.dart';

const double actionAreaHeight = 150;

const double composerFieldMaxHeight = 208;

bool _asksQuestions(BridgeRequest? request) =>
    request != null && request.approval == null;

const browserAnnotationsWhileEditing =
    'Finish editing the queued message before sending a Browser annotation.';

class ActionArea extends StatefulWidget {
  const ActionArea({
    super.key,
    required this.state,
    required this.composer,
    this.composerFocus,
    this.chatSettings,
  });

  final SessionState state;
  final TextEditingController composer;
  final FocusNode? composerFocus;

  final ChatSettingsController? chatSettings;

  @override
  State<ActionArea> createState() => _ActionAreaState();
}

class _ActionAreaState extends State<ActionArea> {
  bool _questioning = false;

  @override
  void initState() {
    super.initState();
    _questioning = _asksQuestions(widget.state.thread.request.value);
    widget.state.thread.request.addListener(_changed);
  }

  @override
  void dispose() {
    widget.state.thread.request.removeListener(_changed);
    super.dispose();
  }

  void _changed() {
    final questioning = _asksQuestions(widget.state.thread.request.value);
    if (_questioning && !questioning) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted) widget.composerFocus?.requestFocus();
      });
    }
    _questioning = questioning;
  }

  @override
  Widget build(BuildContext context) {
    final state = widget.state;
    return Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        _HostReconnecting(state: state),
        Flexible(
          child: ListenableBuilder(
            listenable: Listenable.merge([
              state.thread.request,
              state.thread.handoff,
            ]),
            builder: (context, _) {
              final move = state.thread.handoff.value;
              if (move != null) {
                return SizedBox(
                  height: actionAreaHeight,
                  child: HandoffNotice(
                    state: state,
                    handoff: move,
                    onRetry: () {
                      final listed = state.thread.handoffListing;
                      if (listed != null) {
                        unawaited(
                          handoffSession(
                            context,
                            state,
                            listed,
                            nameOf: (address) =>
                                state.hostLabel?.call(address) ?? 'Agent host',
                          ),
                        );
                      }
                    },
                  ),
                );
              }
              final request = state.thread.request.value;
              return request != null && request.approval == null
                  ? SizedBox(
                      height: actionAreaHeight,
                      child: QuestionCard(
                        key: ValueKey(request.id),
                        request: request,
                        state: state,
                      ),
                    )
                  : Composer(
                      state: state,
                      controller: widget.composer,
                      focusNode: widget.composerFocus,
                      chatSettings: widget.chatSettings,
                    );
            },
          ),
        ),
      ],
    );
  }
}

const reconnectWarningGrace = Duration(seconds: 2);

class _HostReconnecting extends StatefulWidget {
  const _HostReconnecting({required this.state});

  final SessionState state;

  @override
  State<_HostReconnecting> createState() => _HostReconnectingState();
}

class _HostReconnectingState extends State<_HostReconnecting> {
  Timer? _grace;
  bool _elapsed = false;

  @override
  void initState() {
    super.initState();
    widget.state.sessionProblem.addListener(_changed);
    _changed();
  }

  @override
  void dispose() {
    widget.state.sessionProblem.removeListener(_changed);
    _grace?.cancel();
    super.dispose();
  }

  void _changed() {
    if (widget.state.sessionProblem.value == null) {
      _grace?.cancel();
      _grace = null;
      if (_elapsed) setState(() => _elapsed = false);
    } else if (_grace == null && !_elapsed) {
      _grace = Timer(reconnectWarningGrace, () {
        _grace = null;
        setState(() => _elapsed = true);
      });
    }
  }

  @override
  Widget build(BuildContext context) => _elapsed
      ? ListenableBuilder(
          listenable: Listenable.merge([
            widget.state.sessionProblem,
            widget.state.thread.hostName,
          ]),
          builder: (context, _) {
            final problem = widget.state.sessionProblem.value;
            if (problem == null) return const SizedBox.shrink();
            final label =
                widget.state.thread.hostName.value ?? 'The agent host';
            return Padding(
              padding: const EdgeInsets.only(bottom: WsMetrics.space3),
              child: WarningNotice('$label is reconnecting. $problem'),
            );
          },
        )
      : const SizedBox.shrink();
}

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

class _ComposerState extends State<Composer> {
  BridgeTurn? _editing;
  final _primary = GlobalKey<PrimaryActionState>();
  final _submitting = <ThreadSession>[];
  final _menu = OverlayPortalController();
  var _choices = const <MentionChoice>[];
  var _found = const <MentionChoice>[];
  String? _foundFor;
  var _chosen = 0;
  String? _dismissedFor;
  var _lookups = 0;
  late DraftKey _draftKey;
  ComposerAttachments get _attachments =>
      widget.state.composerDrafts.attachments;

  List<BridgeRequest> get _waitingApprovals => [
    for (final request in widget.state.thread.requests.value)
      if (request.approval != null) request,
  ];

  bool get steerFirst =>
      _waitingApprovals.isNotEmpty ||
      (widget.chatSettings?.value.followUp ?? FollowUp.steer) == FollowUp.steer;

  void _settingsChanged() => setState(() {});

  @override
  void initState() {
    super.initState();
    _draftKey = widget.state.composerDrafts.key;
    widget.state.composerDrafts.addListener(_draftsChanged);
    widget.chatSettings?.addListener(_settingsChanged);
    widget.controller.addListener(_offer);
    widget.state.agents.list.addListener(_offer);
    widget.state.toolsChanged.addListener(_toolsChanged);
    widget.state.annotationSend.addListener(_sendAnnotated);
    widget.state.attachPaths.addListener(_attachRequested);
    widget.state.lastCitation.addListener(_citeAdded);
    widget.focusNode?.onKeyEvent = _keyEvent;
    HardwareKeyboard.instance.addHandler(_watchPaste);
  }

  void _citeAdded() {
    final cite = widget.state.lastCitation.value;
    if (cite == null) return;
    final value = widget.controller.value;
    final at = value.selection.isValid
        ? value.selection
        : TextSelection.collapsed(offset: value.text.length);
    final token = assistantCitationLink(cite);
    widget.controller.value = TextEditingValue(
      text: value.text.replaceRange(at.start, at.end, token),
      selection: TextSelection.collapsed(offset: at.start + token.length),
    );
    widget.focusNode?.requestFocus();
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
      for (final path in pasted.files)
        MediaSource.file(
          _nameOf(path),
          path,
          await MediaPlatform.fileSize(path),
        ),
    ];
  }

  Future<void> _pickFiles() => _addFiles(MediaPlatform.pickFiles());

  void _attachRequested() {
    final paths = widget.state.attachPaths.value;
    if (paths.isEmpty) return;
    widget.state.attachPaths.value = const [];
    unawaited(
      _addFiles(
        Future.wait([
          for (final path in paths)
            MediaPlatform.fileSize(path)
                .then((size) => MediaSource.file(_nameOf(path), path, size)),
        ]),
      ),
    );
  }

  bool _attachmentsCanSend() {
    if (_attachments.elsewhere(widget.state.composerAddress)) {
      widget.state.notify(
        NoticeLevel.error,
        'These files are on another agent host. Remove them to send.',
      );
      return false;
    }
    return _attachments.canSend;
  }

  Future<void> _dropped(DropDoneDetails details) =>
      _addFiles(_droppedFiles(details));

  Future<List<MediaSource>> _droppedFiles(DropDoneDetails details) async => [
    for (final item in details.files)
      if (item is! DropItemDirectory)
        MediaSource.file(
          _nameOf(item.path),
          item.path,
          await MediaPlatform.fileSize(item.path),
        ),
  ];

  Future<void> _addFiles(Future<List<MediaSource>> sources) async {
    final refused = await _attachments.add(
      sources,
      widget.state.composerAddress,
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
    if (old.focusNode != widget.focusNode) {
      old.focusNode?.onKeyEvent = null;
      widget.focusNode?.onKeyEvent = _keyEvent;
    }
  }

  void _draftsChanged() {
    final key = widget.state.composerDrafts.key;
    if (key == _draftKey) return;
    _draftKey = key;
    _lookups++;
    if (_menu.isShowing) _menu.hide();
    setState(() {
      _choices = const [];
      _found = const [];
      _foundFor = null;
      _chosen = 0;
      _dismissedFor = null;
    });
  }

  @override
  void dispose() {
    widget.state.composerDrafts.removeListener(_draftsChanged);
    widget.controller.removeListener(_offer);
    widget.chatSettings?.removeListener(_settingsChanged);
    widget.state.agents.list.removeListener(_offer);
    widget.state.toolsChanged.removeListener(_toolsChanged);
    widget.state.annotationSend.removeListener(_sendAnnotated);
    widget.state.attachPaths.removeListener(_attachRequested);
    widget.state.lastCitation.removeListener(_citeAdded);
    widget.focusNode?.onKeyEvent = null;
    HardwareKeyboard.instance.removeHandler(_watchPaste);
    super.dispose();
  }

  KeyEventResult _keyEvent(FocusNode node, KeyEvent event) {
    final latest = widget.state.thread.queued.value.lastOrNull;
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

  void _toolsChanged() {
    _foundFor = null;
    _offer();
  }

  void _offer() {
    final state = widget.state;
    if (!identical(widget.controller, state.composerDrafts.composer)) return;
    final value = widget.controller.value;
    final mention = mentionOf(value);
    final key = mention == null ? null : '${mention.trigger}${mention.query}';
    if (key != _foundFor) {
      _foundFor = key;
      _found = const [];
      if (mention != null && state.thread.session != null) {
        unawaited(_find(mention.trigger, mention.query));
      }
    }
    final own = state.agents.ofThread(
      state.thread.session?.id,
      state.thread.address,
    );
    final choices = value.text == _dismissedFor || state.thread.session == null
        ? const <MentionChoice>[]
        : [
            ...mentionChoices(
              value,
              agents: [
                for (final hosted in state.agents.list.value)
                  if (hosted.address == state.thread.address &&
                      hosted.agent.named &&
                      hosted != own)
                    (
                      name: hosted.name,
                      label: hosted.title,
                      detail: hosted.title == hosted.name
                          ? 'Agent'
                          : hosted.name,
                      kind: MentionKind.agent,
                      icon: hosted.agent.icon,
                    ),
              ],
            ),
            ..._found,
          ];
    if (choices.isEmpty && _choices.isEmpty) return;
    setState(() {
      if (!listEquals(choices, _choices)) _chosen = 0;
      _choices = choices;
    });
    choices.isEmpty ? _menu.hide() : _menu.show();
  }

  Future<void> _find(String trigger, String query) async {
    final lookups = _lookups;
    final List<MentionChoice> found;
    try {
      found = trigger == '@'
          ? [
              for (final entry
                  in await widget.state.thread.git.value.backend.searchEntries(
                    query,
                    8,
                  ))
                (
                  name: entry.path,
                  detail: entry.directory ? 'Folder' : 'File',
                  label: null,
                  kind: MentionKind.file,
                  icon: '',
                ),
            ]
          : await _catalogChoices(trigger, query);
    } on Object {
      return;
    }
    if (!mounted || lookups != _lookups || '$trigger$query' != _foundFor) {
      return;
    }
    _found = found;
    _offer();
  }

  Future<List<MentionChoice>> _catalogChoices(
    String trigger,
    String query,
  ) async {
    final catalog = await widget.state.thread.providerCatalog();
    if (catalog == null) return const [];
    final wanted = query.toLowerCase();
    return trigger == r'$'
        ? [
            for (final skill in catalog.skills)
              if (skill.name.toLowerCase().contains(wanted))
                (
                  name: skill.name,
                  detail: skill.description,
                  label: null,
                  kind: MentionKind.skill,
                  icon: '',
                ),
          ]
        : [
            for (final command in catalog.commands)
              if (command.name.toLowerCase().contains(wanted))
                (
                  name: command.name,
                  detail: command.description,
                  label: null,
                  kind: MentionKind.command,
                  icon: '',
                ),
          ];
  }

  void _take(MentionChoice choice) {
    final text =
        '${switch (choice.kind) {
          MentionKind.skill => r'$',
          MentionKind.command => '/',
          _ => '@',
        }}${choice.name} ';
    replaceDraft(
      widget.controller,
      TextEditingValue(
        text: text,
        selection: TextSelection.collapsed(offset: text.length),
      ),
    );
  }

  KeyEventResult _menuKey(KeyEvent event) {
    if (!_menu.isShowing || event is KeyUpEvent) return KeyEventResult.ignored;
    if (event.logicalKey == LogicalKeyboardKey.tab) {
      _take(_choices[_chosen]);
      return KeyEventResult.handled;
    }
    if (event.logicalKey == LogicalKeyboardKey.escape) {
      _dismissedFor = widget.controller.text;
      _offer();
      return KeyEventResult.handled;
    }
    return Picker(
      count: _choices.length,
      chosen: _chosen,
      onChoose: (index) => setState(() => _chosen = index),
      onTake: (index) => _take(_choices[index]),
    ).key(event);
  }

  void _sendAnnotated() {
    if (_editing != null) {
      widget.state.notify(NoticeLevel.error, browserAnnotationsWhileEditing);
      return;
    }
    _send(
      steer: widget.state.thread.status.value != RunStatus.idle && steerFirst,
    );
  }

  void _send({required bool steer}) {
    final drafts = widget.state.composerDrafts;
    if (!identical(widget.controller, drafts.composer)) return;
    final typed = drafts.composer.text.trim();
    final files = _attachments.ready;
    final reviews = widget.state.thread.diff.comments.value;
    final annotations = widget.state.annotations.value;
    final issued = widget.state.thread.issue.value != null;
    if ((typed.isEmpty &&
            files.isEmpty &&
            reviews.isEmpty &&
            annotations.isEmpty &&
            !issued) ||
        !_attachmentsCanSend()) {
      return;
    }
    final text = typed.isEmpty && !issued ? attachmentOnlyPrompt : typed;
    final from = _attachments;
    final taken = drafts.takeSent();
    final target = _editing;
    final editing = widget.state.thread.queued.value
        .where((turn) => turn.number == target?.number)
        .firstOrNull;
    if (target != null) setState(() => _editing = null);
    if (editing != null) {
      unawaited(widget.state.thread.editQueued(editing, text));
    } else {
      if (steer || widget.state.thread.status.value == RunStatus.idle) {
        widget.state.scrollChatToEnd.value++;
      }
      unawaited(
        _deliver(
          widget.state.thread,
          text,
          steer: steer,
          decline: _waitingApprovals,
          taken: taken,
          from: from,
          attachments: files,
          reviewComments: reviews,
          previewAnnotations: annotations,
        ),
      );
    }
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

  Future<void> _deliver(
    ThreadSession owner,
    String text, {
    required bool steer,
    List<BridgeRequest> decline = const [],
    required ({DraftKey key, String text}) taken,
    required ComposerAttachments from,
    List<BridgeAttachment> attachments = const [],
    List<BridgeReviewComment> reviewComments = const [],
    List<BridgePreviewAnnotation> previewAnnotations = const [],
  }) async {
    final thread = owner.key.thread;
    final typedIn = taken.key == draftOfThread(owner.key);
    widget.state.removeAnnotations(previewAnnotations);
    _keepReviews(owner, owner.diff.comments.value, sent: reviewComments);
    setState(() => _submitting.add(owner));
    final sent = await owner.send(
      text,
      steer: steer,
      attachments: attachments,
      reviewComments: reviewComments,
      previewAnnotations: previewAnnotations,
      decline: decline,
    );
    _submitting.remove(owner);
    if (mounted) setState(() {});
    if (sent) from.forget(attachments);
    if (!sent && reviewComments.isNotEmpty) {
      owner.diff.comments.value = [
        ...reviewComments,
        ...owner.diff.comments.value,
      ];
    }
    if (!sent && previewAnnotations.isNotEmpty) {
      widget.state.restoreAnnotations(thread, previewAnnotations);
    }
    if (!sent) {
      widget.state.composerDrafts.merge(
        typedIn ? draftOfThread(owner.key) : taken.key,
        taken.text,
      );
    }
  }

  void _sendInNewThread(SessionState state) {
    final drafts = state.composerDrafts;
    if (!identical(widget.controller, drafts.composer)) return;
    final typed = drafts.composer.text.trim();
    final files = _attachments.ready;
    final root = state.thread.root;
    if ((typed.isEmpty && files.isEmpty) ||
        !_attachments.canSend ||
        _attachments.elsewhere(state.composerAddress) ||
        state.thread.session == null ||
        root == null) {
      return;
    }
    final text = typed.isEmpty ? attachmentOnlyPrompt : typed;
    final from = _attachments;
    final taken = drafts.takeSent();
    state.newSession(start: (address: state.thread.address, root: root));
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

  void _sendQueuedNow(SessionState state) {
    final first = state.thread.queued.value.firstOrNull;
    if (first != null) unawaited(state.thread.sendQueuedNow(first));
  }

  void _edit(BridgeTurn turn) {
    setState(() => _editing = turn);
    replaceDraft(
      widget.controller,
      TextEditingValue(
        text: turn.prompt,
        selection: TextSelection.collapsed(offset: turn.prompt.length),
      ),
    );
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
        replaceDraft(
          controller,
          TextEditingValue(
            text: text,
            selection: TextSelection.collapsed(offset: text.length),
          ),
        );
      },
      builder: (context, hovering, _) => DropTarget(
        onDragDone: (details) => unawaited(_dropped(details)),
        child: InputCard(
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
              state.thread.status,
              state.thread.items,
              state.thread.queued,
              state.thread.turns,
              state.thread.request,
              state.agents.open,
              state.open,
              state.annotations,
              state.thread.diff.comments,
              state.thread.starting,
              state.thread.openFailed,
              state.thread.issue,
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
                      onPressed: () => unawaited(
                        state.agents.show(state.agents.open.value!),
                      ),
                    ),
                  ],
                );
              }
              final busy = state.thread.status.value != RunStatus.idle;
              final attaching =
                  state.thread.session == null &&
                  (state.thread.starting.value || !state.thread.draft);
              final sendable =
                  (controller.text.trim().isNotEmpty ||
                      _attachments.ready.isNotEmpty ||
                      state.thread.diff.comments.value.isNotEmpty ||
                      state.annotations.value.isNotEmpty ||
                      state.thread.issue.value != null) &&
                  _attachments.canSend &&
                  !attaching;
              final submitting =
                  !sendable && _submitting.contains(state.thread);
              final blocked = _attachments.uploading
                  ? 'Wait for the uploads to finish'
                  : _attachments.failed
                  ? 'Retry or remove the failed uploads to send'
                  : state.thread.starting.value
                  ? 'Sending when ready'
                  : state.thread.openFailed.value
                  ? openFailure
                  : attaching
                  ? 'Loading the thread…'
                  : submitting
                  ? 'Submitting message'
                  : 'Type a message first';
              final pending = state.thread.request.value;
              final approval = pending?.approval;
              final approving = approval != null;
              final queued = state.thread.queued.value;
              final editing = queued
                  .where((turn) => turn.number == _editing?.number)
                  .firstOrNull;
              return Column(
                mainAxisSize: MainAxisSize.min,
                children: [
                  if (queued.isNotEmpty)
                    Padding(
                      padding: const EdgeInsets.only(bottom: WsMetrics.space2),
                      child: _Queue(
                        state: state,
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
                        state: state,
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
                                  StartIssueChip(thread: state.thread),
                                  ValueListenableBuilder(
                                    valueListenable: state.thread.diff.comments,
                                    builder: (context, comments, _) =>
                                        comments.isEmpty
                                        ? const SizedBox.shrink()
                                        : Padding(
                                            padding: const EdgeInsets.only(
                                              bottom: WsMetrics.space2,
                                            ),
                                            child: ChipRow(
                                              items: comments,
                                              label: reviewCommentLabel,
                                              removeTooltip:
                                                  'Remove review comment',
                                              maxWidth: double.infinity,
                                              onRemove: (comment) =>
                                                  _keepReviews(
                                                    state.thread,
                                                    comments,
                                                    removing: comment,
                                                  ),
                                            ),
                                          ),
                                  ),
                                  ValueListenableBuilder(
                                    valueListenable: state.annotations,
                                    builder: (context, annotations, _) =>
                                        annotations.isEmpty
                                        ? const SizedBox.shrink()
                                        : Padding(
                                            padding: const EdgeInsets.only(
                                              bottom: WsMetrics.space2,
                                            ),
                                            child: ChipRow(
                                              items: annotations,
                                              label: browserAnnotationLabel,
                                              removeTooltip:
                                                  'Remove annotation',
                                              onRemove: (annotation) =>
                                                  state.removeAnnotations([
                                                    annotation,
                                                  ]),
                                            ),
                                          ),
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
                              Command.queue: () =>
                                  _send(steer: busy && !steerFirst),
                              Command.steerQueued: () => _sendQueuedNow(state),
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
                                  _menuKey(event) == KeyEventResult.handled
                                  ? KeyEventResult.handled
                                  : event is KeyRepeatEvent &&
                                        [
                                              Command.send,
                                              Command.queue,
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
                                controller: _menu,
                                height: MentionMenu.heightFor(_choices),
                                menu: (context) => MentionMenu(
                                  choices: _choices,
                                  chosen: _chosen,
                                  onChoose: _take,
                                  onHover: (index) =>
                                      setState(() => _chosen = index),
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
                                            WsMetrics.lhComposer /
                                            WsMetrics.fsUi,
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
                      LiquidIconButton(
                        icon: LucideIcons.paperclip,
                        tooltip: 'Attach files',
                        onPressed: () => unawaited(_pickFiles()),
                      ),
                      const SizedBox(width: WsMetrics.space2),
                      Expanded(child: ComposerChips(state: state)),
                      const SizedBox(width: WsMetrics.space3),
                      PrimaryAction(
                        key: _primary,
                        thread: state.thread,
                        running: busy,
                        turn: state.thread.turns.value
                            .where(
                              (turn) => turn.status == BridgeTurnStatus.running,
                            )
                            .firstOrNull
                            ?.number,
                        sendable: sendable,
                        editing: editing != null,
                        sending: state.thread.starting.value || submitting,
                        steerFirst: steerFirst,
                        blocked: blocked,
                        onSend: _send,
                        onStop: () => unawaited(state.thread.stop()),
                      ),
                    ],
                  ),
                ],
              );
            },
          ),
        ),
      ),
    );
    return Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Flexible(
          child: ValueListenableBuilder(
            valueListenable: state.thread.sessionBuiltIn,
            builder: (context, opened, _) =>
                card(opened || state.thread.builtIn),
          ),
        ),
        ListenableBuilder(
          listenable: state.thread.items,
          builder: (context, _) => state.thread.items.value.isEmpty
              ? Padding(
                  padding: const EdgeInsets.only(top: WsMetrics.space2),
                  child: StartStrip(state: state),
                )
              : const SizedBox.shrink(),
        ),
      ],
    );
  }
}

String _nameOf(String path) => path.split(RegExp(r'[/\\]')).last;

class _QueueIcon extends StatelessWidget {
  const _QueueIcon({
    required this.icon,
    required this.message,
    required this.onTap,
  });

  final IconData icon;
  final String message;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) => Tooltip(
    message: message,
    child: InkWell(
      onTap: onTap,
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space2),
        child: Icon(icon, size: 12, color: context.ws.textFaint),
      ),
    ),
  );
}

class _Queue extends StatelessWidget {
  const _Queue({
    required this.state,
    required this.turns,
    required this.editing,
    required this.onEdit,
    required this.onCancelEdit,
  });

  final SessionState state;
  final List<BridgeTurn> turns;

  final BridgeTurn? editing;
  final ValueChanged<BridgeTurn> onEdit;
  final VoidCallback onCancelEdit;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final small = TextStyle(color: ws.textFaint, fontSize: WsMetrics.fsSmall);
    return ConstrainedBox(
      constraints: const BoxConstraints(maxHeight: 56),
      child: ListView(
        shrinkWrap: true,
        children: [
          for (final (index, turn) in turns.indexed)
            Row(
              children: [
                Expanded(
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      ValueListenableBuilder(
                        valueListenable: state.thread.savingQueued,
                        builder: (context, saving, _) => Text(
                          saving.contains(turn.number)
                              ? 'Saving'
                              : 'Queued message ${index + 1} of ${turns.length}, not sent',
                          style: small,
                        ),
                      ),
                      Text(
                        turn.prompt,
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: TextStyle(
                          color: ws.textMuted,
                          fontSize: WsMetrics.fsCompact,
                        ),
                      ),
                    ],
                  ),
                ),
                if (turn.number == editing?.number) ...[
                  Text('Editing in the composer', style: small),
                  GhostButton(label: 'Cancel', onPressed: onCancelEdit),
                ] else ...[
                  GhostButton(
                    label: 'Send now',
                    icon: LucideIcons.arrowUp,
                    onPressed: () =>
                        unawaited(state.thread.sendQueuedNow(turn)),
                  ),
                  _QueueIcon(
                    icon: LucideIcons.pencil,
                    message: 'Edit in the composer',
                    onTap: () => onEdit(turn),
                  ),
                  _QueueIcon(
                    icon: LucideIcons.x,
                    message: 'Remove from queue',
                    onTap: () => unawaited(state.thread.cancelQueued(turn)),
                  ),
                ],
              ],
            ),
        ],
      ),
    );
  }
}
