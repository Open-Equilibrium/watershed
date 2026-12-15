import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';

import 'package:desktop_drop/desktop_drop.dart';

import '../controls.dart';
import 'chat_settings.dart';
import '../diff/review_comments.dart';
import '../browser/browser_pick.dart';
import '../text.dart';
import '../menu.dart';
import '../rust/api/attachments.dart';
import '../rust/api/events.dart';
import '../rust/api/session.dart';
import '../rust/api/thread.dart';
import '../session/assistant_citation.dart';
import '../session/session_state.dart';
import '../shortcuts/keymap.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/media_block.dart';
import '../workspace/paste.dart';
import 'attachment_strip.dart';
import 'citation_comment.dart';
import 'composer_attachments.dart';
import 'files_panel.dart';
import 'mention_menu.dart';
import 'handoff_notice.dart';
import 'handoff_dialog.dart';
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
    required this.onSent,
    this.composerFocus,
    this.chatSettings,
  });

  final SessionState state;
  final TextEditingController composer;
  final FocusNode? composerFocus;

  final VoidCallback onSent;

  final ChatSettingsController? chatSettings;

  @override
  State<ActionArea> createState() => _ActionAreaState();
}

class _ActionAreaState extends State<ActionArea> {
  bool _questioning = false;

  @override
  void initState() {
    super.initState();
    _questioning = _asksQuestions(widget.state.request.value);
    widget.state.request.addListener(_changed);
  }

  @override
  void dispose() {
    widget.state.request.removeListener(_changed);
    super.dispose();
  }

  void _changed() {
    final questioning = _asksQuestions(widget.state.request.value);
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
        ListenableBuilder(
          listenable: Listenable.merge([state.request, state.handoff]),
          builder: (context, _) {
            final move = state.handoff.value;
            if (move != null) {
              return SizedBox(
                height: actionAreaHeight,
                child: HandoffNotice(
                  state: state,
                  handoff: move,
                  onRetry: () {
                    final listed = state.handoffListing;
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
            final request = state.request.value;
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
                    onSent: widget.onSent,
                    chatSettings: widget.chatSettings,
                  );
          },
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
            widget.state.hostName,
          ]),
          builder: (context, _) {
            final problem = widget.state.sessionProblem.value;
            if (problem == null) return const SizedBox.shrink();
            final label = widget.state.hostName.value ?? 'The agent host';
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
    required this.onSent,
    this.focusNode,
    this.chatSettings,
  });

  final SessionState state;
  final TextEditingController controller;
  final FocusNode? focusNode;
  final VoidCallback onSent;

  final ChatSettingsController? chatSettings;

  @override
  State<Composer> createState() => _ComposerState();
}

class _ComposerState extends State<Composer> {
  BridgeTurn? _editing;
  final _menu = OverlayPortalController();
  var _choices = const <MentionChoice>[];
  var _found = const <MentionChoice>[];
  String? _foundFor;
  var _chosen = 0;
  String? _dismissedFor;
  late final _attachments = ComposerAttachments(
    upload: (address, kind, name, mimeType, bytes) =>
        widget.state.uploadAttachment(address, kind, name, mimeType, bytes),
    discard: (address, id) => widget.state.discardAttachment(address, id),
  );

  bool get steerFirst =>
      (widget.chatSettings?.value.followUp ?? FollowUp.steer) == FollowUp.steer;

  void _settingsChanged() => setState(() {});

  @override
  void initState() {
    super.initState();
    widget.chatSettings?.addListener(_settingsChanged);
    widget.controller.addListener(_offer);
    widget.state.runningInstances.addListener(_offer);
    widget.state.agents.list.addListener(_offer);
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
    final token = assistantCitationToken(cite);
    widget.controller.value = TextEditingValue(
      text: value.text.replaceRange(at.start, at.end, token),
      selection: TextSelection.collapsed(offset: at.start + token.length),
    );
    widget.focusNode?.requestFocus();
  }

  void _removeToken(String token) {
    final value = widget.controller.value;
    if (!value.text.contains(token)) return;
    final text = value.text.replaceAll(token, '');
    widget.controller.value = TextEditingValue(
      text: text,
      selection: TextSelection.collapsed(offset: text.length),
    );
  }

  List<AssistantCitation> _quoted(String typed) => [
    for (final cite in widget.state.citations.value)
      if (typed.contains(assistantCitationToken(cite))) cite,
  ];

  bool _watchPaste(KeyEvent event) {
    if (event is KeyDownEvent &&
        isPaste(event) &&
        (widget.focusNode?.hasFocus ?? false)) {
      unawaited(_pasteFiles());
    }
    return false;
  }

  Future<void> _pasteFiles() async {
    final Pasted pasted;
    try {
      pasted = await readClipboard();
    } on Object {
      return;
    }
    final sources = [
      if (pasted.image case final image?)
        MediaSource.bytes('Pasted image.png', image),
      for (final path in pasted.files)
        MediaSource.file(
          _nameOf(path),
          path,
          await MediaPlatform.fileSize(path),
        ),
    ];
    await _addFiles(sources);
  }

  Future<void> _pickFiles() async => _addFiles(await MediaPlatform.pickFiles());

  void _attachRequested() {
    final paths = widget.state.attachPaths.value;
    if (paths.isEmpty) return;
    widget.state.attachPaths.value = const [];
    unawaited(
      Future.wait([
        for (final path in paths)
          MediaPlatform.fileSize(path)
              .then((size) => MediaSource.file(_nameOf(path), path, size)),
      ]).then(_addFiles),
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

  Future<void> _dropped(DropDoneDetails details) async {
    final sources = [
      for (final item in details.files)
        if (item is! DropItemDirectory)
          MediaSource.file(
            _nameOf(item.path),
            item.path,
            await MediaPlatform.fileSize(item.path),
          ),
    ];
    await _addFiles(sources);
  }

  Future<void> _addFiles(List<MediaSource> sources) async {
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

  @override
  void dispose() {
    widget.controller.removeListener(_offer);
    widget.chatSettings?.removeListener(_settingsChanged);
    widget.state.runningInstances.removeListener(_offer);
    widget.state.agents.list.removeListener(_offer);
    widget.state.annotationSend.removeListener(_sendAnnotated);
    widget.state.attachPaths.removeListener(_attachRequested);
    widget.state.lastCitation.removeListener(_citeAdded);
    widget.focusNode?.onKeyEvent = null;
    HardwareKeyboard.instance.removeHandler(_watchPaste);
    _attachments.dispose();
    super.dispose();
  }

  KeyEventResult _keyEvent(FocusNode node, KeyEvent event) {
    final latest = widget.state.queued.value.lastOrNull;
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

  void _offer() {
    final value = widget.controller.value;
    final state = widget.state;
    final mention = mentionOf(value);
    final key = mention == null ? null : '${mention.trigger}${mention.query}';
    if (key != _foundFor) {
      _foundFor = key;
      _found = const [];
      if (mention != null && state.session != null) {
        unawaited(_find(mention.trigger, mention.query));
      }
    }
    final own = state.agents.ofThread(state.session?.id, state.sessionAddress);
    final choices = value.text == _dismissedFor || state.session == null
        ? const <MentionChoice>[]
        : [
            ...mentionChoices(
              value,
              state.runningInstances.value,
              agents: [
                for (final hosted in state.agents.list.value)
                  if (hosted.address == state.sessionAddress &&
                      hosted.agent.named &&
                      hosted != own)
                    (
                      name: hosted.name,
                      detail: 'Agent',
                      kind: MentionKind.agent,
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
    final List<MentionChoice> found;
    try {
      found = trigger == '@'
          ? [
              for (final entry
                  in await widget.state.git.value.backend.searchEntries(
                    query,
                    8,
                  ))
                (
                  name: entry.path,
                  detail: entry.directory ? 'Folder' : 'File',
                  kind: MentionKind.file,
                ),
            ]
          : await _catalogChoices(trigger, query);
    } on Object {
      return;
    }
    if (!mounted || '$trigger$query' != _foundFor) return;
    _found = found;
    _offer();
  }

  Future<List<MentionChoice>> _catalogChoices(
    String trigger,
    String query,
  ) async {
    final catalog = await widget.state.providerCatalog();
    if (catalog == null) return const [];
    final wanted = query.toLowerCase();
    return trigger == r'$'
        ? [
            for (final skill in catalog.skills)
              if (skill.name.toLowerCase().contains(wanted))
                (
                  name: skill.name,
                  detail: skill.description,
                  kind: MentionKind.skill,
                ),
          ]
        : [
            for (final command in catalog.commands)
              if (command.name.toLowerCase().contains(wanted))
                (
                  name: command.name,
                  detail: command.description,
                  kind: MentionKind.command,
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
    writeText(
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
    _send(steer: widget.state.status.value != RunStatus.idle && steerFirst);
  }

  void _send({required bool steer}) {
    final typed = widget.controller.text.trim();
    final files = _attachments.ready;
    final reviews = widget.state.diff.comments.value;
    final annotations = widget.state.annotations.value;
    final cited = _quoted(typed);
    if ((typed.isEmpty &&
            files.isEmpty &&
            reviews.isEmpty &&
            annotations.isEmpty &&
            cited.isEmpty) ||
        !_attachmentsCanSend()) {
      return;
    }
    final text = expandAssistantCitations(
      typed.isEmpty && cited.isEmpty ? attachmentOnlyPrompt : typed,
      cited,
    );
    widget.state.setCitations(const []);
    final draft = widget.controller.value;
    widget.onSent();
    final target = _editing;
    final editing = widget.state.queued.value
        .where((turn) => turn.number == target?.number)
        .firstOrNull;
    if (target != null) setState(() => _editing = null);
    if (editing != null) {
      unawaited(widget.state.editQueued(editing, text));
    } else {
      final declining = [
        for (final request in widget.state.requests.value)
          if (request.approval != null) request,
      ];
      unawaited(
        _deliver(
          text,
          steer: steer || declining.isNotEmpty,
          decline: declining,
          draft: draft,
          attachments: files,
          reviewComments: reviews,
          previewAnnotations: annotations,
          cited: cited,
        ),
      );
    }
  }

  void _keepReviews(
    SessionState state,
    List<BridgeReviewComment> comments, {
    BridgeReviewComment? removing,
    List<BridgeReviewComment> sent = const [],
  }) {
    state.diff.comments.value = [
      for (final comment in comments)
        if (!identical(comment, removing) &&
            !sent.any((gone) => identical(gone, comment)))
          comment,
    ];
  }

  Future<void> _deliver(
    String text, {
    required bool steer,
    List<BridgeRequest> decline = const [],
    required TextEditingValue draft,
    List<BridgeAttachment> attachments = const [],
    List<BridgeReviewComment> reviewComments = const [],
    List<BridgePreviewAnnotation> previewAnnotations = const [],
    List<AssistantCitation> cited = const [],
  }) async {
    final thread = widget.state.session?.id;
    widget.state.removeAnnotations(previewAnnotations);
    for (final request in decline) {
      await widget.state.respond(request, 'decline');
    }
    final sent = await widget.state.send(
      text,
      steer: steer,
      attachments: attachments,
      reviewComments: reviewComments,
      previewAnnotations: previewAnnotations,
    );
    if (sent) _attachments.clear();
    if (!sent && cited.isNotEmpty) widget.state.restoreCitations(thread, cited);
    if (sent && reviewComments.isNotEmpty) {
      _keepReviews(
        widget.state,
        widget.state.diff.comments.value,
        sent: reviewComments,
      );
    }
    if (!sent && previewAnnotations.isNotEmpty) {
      widget.state.restoreAnnotations(thread, previewAnnotations);
    }
    if (sent || !mounted) return;
    final typed = widget.controller.text;
    final kept = typed.trim().isEmpty ? draft.text : '${draft.text}\n\n$typed';
    writeText(
      widget.controller,
      TextEditingValue(
        text: kept,
        selection: TextSelection.collapsed(offset: kept.length),
      ),
    );
  }

  void _sendInNewThread(SessionState state) {
    final typed = widget.controller.text.trim();
    final files = _attachments.ready;
    final root = state.sessionRoot;
    final cited = _quoted(typed);
    if ((typed.isEmpty && files.isEmpty && cited.isEmpty) ||
        !_attachments.canSend ||
        _attachments.elsewhere(state.composerAddress) ||
        state.session == null ||
        root == null) {
      return;
    }
    final text = expandAssistantCitations(
      typed.isEmpty && cited.isEmpty ? attachmentOnlyPrompt : typed,
      cited,
    );
    state.setCitations(const []);
    final draft = widget.controller.value;
    widget.onSent();
    state.chooseStartRoot(
      state.isNoProjectRoot(root) ? null : root,
      address: state.sessionAddress,
    );
    unawaited(
      state.newSession().then(
        (_) => _deliver(
          text,
          steer: false,
          draft: draft,
          attachments: files,
          cited: cited,
        ),
      ),
    );
  }

  void _sendQueuedNow(SessionState state) {
    final first = state.queued.value.firstOrNull;
    if (first != null) unawaited(state.sendQueuedNow(first));
  }

  void _edit(BridgeTurn turn) {
    setState(() => _editing = turn);
    writeText(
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
    final card = DragTarget<FileMention>(
      onWillAcceptWithDetails: (_) => !state.agents.earlier,
      onAcceptWithDetails: (details) {
        final text = withMention(controller.text, details.data.text);
        writeText(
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
          padding: const EdgeInsets.fromLTRB(
            WsMetrics.space5,
            WsMetrics.space4,
            WsMetrics.space4,
            WsMetrics.space4,
          ),
          child: ListenableBuilder(
            listenable: Listenable.merge([
              state.status,
              state.items,
              state.queued,
              state.request,
              state.agents.open,
              state.annotations,
              controller,
              _attachments,
            ]),
            builder: (context, _) {
              if (state.agents.earlier) {
                return Row(
                  children: [
                    Expanded(
                      child: Text(
                        'An earlier thread of ${state.agents.open.value?.name}. '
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
              final busy = state.status.value != RunStatus.idle;
              final sendable =
                  (controller.text.trim().isNotEmpty ||
                      _attachments.ready.isNotEmpty ||
                      state.diff.comments.value.isNotEmpty ||
                      state.annotations.value.isNotEmpty) &&
                  _attachments.canSend;
              final blocked = _attachments.uploading
                  ? 'Wait for the uploads to finish'
                  : _attachments.failed
                  ? 'Retry or remove the failed uploads to send'
                  : 'Type a message first';
              final approving = state.request.value?.approval != null;
              final queued = state.queued.value;
              final editing = queued
                  .where((turn) => turn.number == _editing?.number)
                  .firstOrNull;
              final stopOnly = busy && !sendable && editing == null;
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
                  Column(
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
                                ValueListenableBuilder(
                                  valueListenable: state.diff.comments,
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
                                            onRemove: (comment) => _keepReviews(
                                              state,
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
                                            removeTooltip: 'Remove annotation',
                                            onRemove: (annotation) =>
                                                state.removeAnnotations([
                                                  annotation,
                                                ]),
                                          ),
                                        ),
                                ),
                                ValueListenableBuilder(
                                  valueListenable: state.citations,
                                  builder: (context, cited, _) => cited.isEmpty
                                      ? const SizedBox.shrink()
                                      : Padding(
                                          padding: const EdgeInsets.only(
                                            bottom: WsMetrics.space2,
                                          ),
                                          child: ChipRow(
                                            items: cited,
                                            label: (cite) => cite.label,
                                            removeTooltip: 'Remove citation',
                                            maxWidth: double.infinity,
                                            onTap: (cite) => unawaited(
                                              editCitationComment(
                                                context,
                                                state,
                                                cite,
                                              ),
                                            ),
                                            onRemove: (cite) {
                                              _removeToken(
                                                assistantCitationToken(cite),
                                              );
                                              state.setCitations([
                                                for (final kept in cited)
                                                  if (!identical(kept, cite))
                                                    kept,
                                              ]);
                                            },
                                          ),
                                        ),
                                ),
                                AttachmentStrip(attachments: _attachments),
                              ],
                            ),
                          ),
                        ),
                      CallbackShortcuts(
                        bindings: keys.bind({
                          Command.send: () => _send(steer: busy && steerFirst),
                          Command.queue: () =>
                              _send(steer: busy && !steerFirst),
                          Command.steerQueued: () => _sendQueuedNow(state),
                          Command.sendInNewThread: () =>
                              _sendInNewThread(state),
                          if (busy) Command.stop: state.stop,
                        }),
                        child: Focus(
                          canRequestFocus: false,
                          skipTraversal: true,
                          onKeyEvent: (node, event) =>
                              _menuKey(event) == KeyEventResult.handled
                              ? KeyEventResult.handled
                              : event is KeyRepeatEvent &&
                                    [Command.send, Command.queue, Command.stop]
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
                                  style: Theme.of(context).textTheme.bodyLarge,
                                  decoration: InputDecoration.collapsed(
                                    hintText: approving
                                        ? 'Send a message to decline and redirect the agent'
                                        : state.agents.composing.value
                                        ? 'Describe the agent’s job…'
                                        : 'Ask anything. @ files, \$ skills, / commands',
                                    hintStyle: TextStyle(color: ws.textFaint),
                                  ),
                                ),
                              ),
                            ),
                          ),
                        ),
                      ),
                    ],
                  ),
                  Row(
                    children: [
                      Expanded(
                        child: Row(
                          children: [
                            Flexible(child: ComposerChips(state: state)),
                          ],
                        ),
                      ),
                      LiquidIconButton(
                        icon: LucideIcons.paperclip,
                        tooltip: 'Attach files',
                        onPressed: () => unawaited(_pickFiles()),
                      ),
                      const SizedBox(width: WsMetrics.space3),
                      if (stopOnly)
                        Tooltip(
                          message: 'Interrupt',
                          child: SecondaryButton(
                            label: 'Stop generation',
                            shortcut: keys.label(Command.stop),
                            onPressed: state.stop,
                          ),
                        )
                      else ...[
                        if (busy) ...[
                          Hint(
                            keys.hint(
                              Command.queue,
                              steerFirst ? 'queue' : 'steer',
                            ),
                          ),
                          const SizedBox(width: WsMetrics.space3),
                        ],
                        PrimaryButton(
                          label: editing != null
                              ? 'Update queued message'
                              : busy && !steerFirst
                              ? 'Queue'
                              : busy
                              ? 'Steer'
                              : 'Submit message',
                          shortcut: keys.label(Command.send),
                          onPressed: sendable
                              ? () => _send(steer: busy && steerFirst)
                              : null,
                          disabledReason: blocked,
                        ),
                      ],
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
        card,
        ListenableBuilder(
          listenable: state.items,
          builder: (context, _) => state.items.value.isEmpty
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
                        valueListenable: state.savingQueued,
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
                    onPressed: () => unawaited(state.sendQueuedNow(turn)),
                  ),
                  _QueueIcon(
                    icon: LucideIcons.pencil,
                    message: 'Edit in the composer',
                    onTap: () => onEdit(turn),
                  ),
                  _QueueIcon(
                    icon: LucideIcons.x,
                    message: 'Remove from queue',
                    onTap: () => unawaited(state.cancelQueued(turn)),
                  ),
                ],
              ],
            ),
        ],
      ),
    );
  }
}
