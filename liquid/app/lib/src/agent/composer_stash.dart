import 'dart:async';
import 'dart:convert';

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../controls.dart';
import '../format.dart';
import '../menu.dart';
import '../rust/api/attachments.dart';
import '../rust/api/thread.dart';
import '../session/assistant_citation.dart';
import '../session/pasted_keys.dart';
import '../session/prompt_stash.dart';
import '../session/session_state.dart';
import '../text.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

const _snippetLength = 90;

String stashSnippet(StashedPrompt entry) {
  var text = entry.prompt;
  for (final cite in assistantCitationsIn(text).reversed) {
    text = text.replaceRange(cite.start, cite.end, cite.citation.text);
  }
  text = withSecuredKeyNames(text).trim().replaceAll(RegExp(r'\s+'), ' ');
  if (text.isNotEmpty) {
    final letters = text.characters;
    return letters.length <= _snippetLength
        ? text
        : '${letters.take(_snippetLength).string.trimRight()}…';
  }
  if (entry.threads.isNotEmpty) {
    return entry.threads.map((thread) => thread.title).join(', ');
  }
  final images = entry.images;
  final files = entry.files.where((file) => !file.image).length;
  if (images + files == 0) return '(empty)';
  final noun = files == 0
      ? 'image'
      : images == 0
      ? 'file'
      : 'attachment';
  return '(${plural(images + files, noun)})';
}

class ComposerStash extends ChangeNotifier {
  ComposerStash(this._state, {required this.write}) {
    _stash.addListener(_changed);
  }

  final SessionState _state;
  final ValueChanged<TextEditingValue> write;
  final menu = OverlayPortalController();
  var chosen = 0;
  var _working = false;
  String? _openedOn;

  PromptStash get _stash => _state.stash;

  List<StashedPrompt> get entries => _stash.value;

  bool get open => _openedOn != null;

  void _changed() {
    chosen = chosen.clamp(0, entries.isEmpty ? 0 : entries.length - 1);
    notifyListeners();
  }

  @override
  void dispose() {
    _stash.removeListener(_changed);
    super.dispose();
  }

  void toggle() {
    if (open) return close();
    _openedOn = _state.composerDrafts.composer.text;
    chosen = 0;
    menu.show();
    notifyListeners();
  }

  void close() {
    if (!open) return;
    _openedOn = null;
    menu.hide();
    notifyListeners();
  }

  void typed() {
    if (open && _openedOn != _state.composerDrafts.composer.text) close();
  }

  void choose(int index) {
    if (index == chosen) return;
    chosen = index;
    notifyListeners();
  }

  Picker get picker => Picker(
    count: entries.length,
    chosen: chosen,
    onChoose: choose,
    onTake: (index) => restore(entries[index]),
    onEscape: close,
    width: 480,
  );

  KeyEventResult key(KeyEvent event) {
    if (!open) return KeyEventResult.ignored;
    final keyboard = HardwareKeyboard.instance;
    if (event.logicalKey == LogicalKeyboardKey.backspace &&
        keyboard.isMetaPressed &&
        !keyboard.isShiftPressed &&
        !keyboard.isAltPressed &&
        entries.isNotEmpty) {
      if (event is KeyDownEvent) delete(entries[chosen]);
      return KeyEventResult.handled;
    }
    return picker.key(event);
  }

  void _refuse(String text) => _state.notify(NoticeLevel.error, text);

  Future<bool> _opened() async {
    try {
      await _stash.ready();
      return true;
    } on Object catch (error) {
      _refuse('Could not open the stash; the composer was left as-is: $error');
      return false;
    }
  }

  bool _keysWait() {
    final waits = _state.composerDrafts.keys.isNotEmpty;
    if (waits) _refuse('Secure or remove pending keys before stashing.');
    return waits;
  }

  Set<String?>? _keyHosts(String prompt) {
    final hosts = _state.composerDrafts.hostsOfKeys(
      prompt,
      _state.composerEnvironment,
    );
    if (hosts.length < 2) return hosts;
    _refuse(keysOnAnotherHost);
    return null;
  }

  Future<bool> stashQueued(BridgeTurn turn) async {
    final queued = turn.queued;
    if (_working || queued == null || queued.hasContext || _keysWait()) {
      return false;
    }
    final thread = _state.thread;
    final session = thread.session;
    if (session == null) return false;
    final composer = _state.composerDrafts.composer;
    final prompt = composer.text.trimRight();
    bool same() =>
        identical(_state.thread, thread) &&
        identical(_state.composerDrafts.composer, composer) &&
        composer.text.trimRight() == prompt;
    if (prompt.isEmpty && queued.files.isEmpty) return false;
    final hosts = _keyHosts(prompt);
    if (hosts == null) return false;
    _working = true;
    try {
      if (!await _opened() || !same()) return false;
      final bytes = queued.files.fold(
        utf8.encode(prompt).length,
        (sum, file) => sum + file.sizeBytes,
      );
      if (_stash.refusal(bytes) case final refusal?) {
        _refuse(refusal);
        return false;
      }
      final entry = StashedPrompt(
        stashedMs: _state.clock().millisecondsSinceEpoch,
        prompt: prompt,
        environment: hosts.firstOrNull,
        files: [
          for (final file in queued.files)
            (
              name: file.name,
              image: file.kind == BridgeAttachmentKind.image,
              bytes: (await session.attachmentMedia(file)).bytes,
            ),
        ],
      );
      if (!same()) return false;
      await _stash.add(entry);
      try {
        await session.cancelQueued(turn.number);
      } on Object catch (error) {
        if (!session.outcomeUnknown(error)) {
          _drop(entry);
          _refuse(
            'Could not move the queued message to the stash. '
            'The message is still queued.',
          );
          return false;
        }
        _state.notify(
          NoticeLevel.warning,
          'The connection broke before the host answered. '
          'This prompt is in the stash and may also still be queued.',
        );
      }
      close();
      if (same()) write(TextEditingValue.empty);
      return true;
    } on Object catch (error) {
      _refuse('Could not stash this prompt: $error');
      return false;
    } finally {
      _working = false;
    }
  }

  Future<void> stash() async {
    if (_working || _keysWait()) return;
    final drafts = _state.composerDrafts;
    final key = drafts.key;
    final attachments = drafts.attachments;
    final prompt = drafts.composer.text.trimRight();
    final items = attachments.unsent;
    final thread = _state.thread;
    final reply = drafts.reply;
    final comments = thread.diff.comments;
    final reviews = comments.value;
    final threads = thread.intent.threads.value;
    final annotations = [
      for (final annotation in _state.annotations.value)
        (annotation: annotation, screenshot: _state.screenshotOf(annotation)),
    ];
    final shots = annotations.map((entry) => entry.screenshot).nonNulls;
    bool same() =>
        drafts.key == key &&
        drafts.composer.text.trimRight() == prompt &&
        listEquals(attachments.unsent, items);
    _working = true;
    final opened = await _opened();
    _working = false;
    if (!opened || !same()) return;
    if (prompt.isEmpty &&
        items.isEmpty &&
        shots.isEmpty &&
        threads.isEmpty &&
        attachments.canSend) {
      if (entries.length == 1) return restore(entries.single);
      return toggle();
    }
    final hosts = _keyHosts(prompt);
    if (hosts == null) return;
    if (attachments.failed) {
      return _refuse(
        'Retry or remove failed file uploads before stashing this prompt',
      );
    }
    if (!attachments.canSend) {
      return _refuse('Wait for file uploads before stashing this prompt');
    }
    final bytes = [
      for (final item in items) item.size,
      for (final shot in shots) shot.length,
    ].fold(utf8.encode(prompt).length, (sum, size) => sum + size);
    if (_stash.refusal(bytes) case final refusal?) return _refuse(refusal);
    _working = true;
    try {
      final files = [
        for (final item in items)
          (
            name: item.name,
            image: item.image,
            bytes: await attachments.contentOf(item.key),
          ),
      ];
      if (!same()) return;
      final entry = StashedPrompt(
        stashedMs: _state.clock().millisecondsSinceEpoch,
        prompt: prompt,
        environment: hosts.firstOrNull,
        files: files,
        reply: reply,
        reviews: reviews,
        annotations: annotations,
        threads: threads,
      );
      await _stash.add(entry);
      if (!same()) return _drop(entry);
      close();
      write(TextEditingValue.empty);
      for (final item in items) {
        unawaited(attachments.remove(item.key));
      }
      if (identical(drafts.reply, reply)) drafts.replyTo(null);
      comments.value = [
        for (final comment in comments.value)
          if (!reviews.any((taken) => identical(taken, comment))) comment,
      ];
      final references = thread.intent.threads;
      references.value = [
        for (final reference in references.value)
          if (!threads.contains(reference)) reference,
      ];
      thread.takeAnnotations([
        for (final entry in annotations) entry.annotation,
      ]);
      drafts.setAside();
    } on Object catch (error) {
      _refuse('Could not stash this prompt: $error');
    } finally {
      _working = false;
    }
  }

  void restore(StashedPrompt entry) {
    if (_working) return;
    final drafts = _state.composerDrafts;
    if (entry.environment case final home?) {
      if (home != _state.composerEnvironment) {
        return _refuse(
          'The keys in this prompt are saved on another agent host. '
          'Restore it in a thread there.',
        );
      }
      drafts.keepsKeys(entry.prompt, home);
    }
    final refused = drafts.attachments.addAllOrNone([
      for (final file in entry.files) (name: file.name, bytes: file.bytes),
    ], _state.composerEnvironment);
    if (refused.isNotEmpty) return refused.forEach(_refuse);
    if (_misplaced(entry.reply) case final why?) {
      _state.notify(
        NoticeLevel.warning,
        '$why, so the prompt also stays in the stash.',
      );
    } else {
      _drop(entry);
    }
    close();
    _restoreContext(entry);
    if (entry.prompt.isEmpty) return;
    final typed = drafts.composer.text.trimRight();
    write(
      textAtEnd(typed.isEmpty ? entry.prompt : '$typed\n\n${entry.prompt}'),
    );
  }

  String? _misplaced(AssistantCitation? reply) {
    if (reply == null) return null;
    final key = _state.thread.key;
    if (reply.threadId != key.thread ||
        reply.environmentId != key.environment) {
      return 'The reply in this prompt belongs to another thread';
    }
    return _state.composerDrafts.reply == null
        ? null
        : 'Another reply is pending here';
  }

  void _restoreContext(StashedPrompt entry) {
    final thread = _state.thread;
    final reply = entry.reply;
    if (reply != null && _misplaced(reply) == null) {
      _state.composerDrafts.replyTo(reply);
    }
    if (entry.reviews.isNotEmpty) {
      final comments = thread.diff.comments;
      comments.value = [...comments.value, ...entry.reviews];
    }
    final references = thread.intent.threads;
    references.value = [
      ...references.value,
      for (final reference in entry.threads)
        if (!references.value.contains(reference)) reference,
    ];
    for (final (:annotation, :screenshot) in entry.annotations) {
      thread.annotate(annotation, send: false, screenshot: screenshot);
    }
  }

  void delete(StashedPrompt entry) {
    _drop(entry);
    if (entries.isEmpty) close();
  }

  void _drop(StashedPrompt entry) => unawaited(
    _stash
        .remove(entry)
        .catchError(
          (Object error) =>
              _refuse('This prompt may come back in the stash: $error'),
        ),
  );
}

class StashMenu extends StatelessWidget {
  const StashMenu({super.key, required this.stash, required this.now});

  final ComposerStash stash;
  final DateTime now;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    Widget count(IconData icon, int count) => Row(
      mainAxisSize: MainAxisSize.min,
      spacing: WsMetrics.space1,
      children: [
        Icon(icon, size: WsMetrics.iconSm, color: ws.textFaint),
        Text('$count', style: smallStyle(ws.textFaint)),
      ],
    );
    return stash.picker.menu(
      top: [
        const MenuHeading('Stash'),
        if (stash.entries.isEmpty) const MenuRow(label: 'Nothing stashed yet.'),
      ],
      (index, take) {
        final entry = stash.entries[index];
        final snippet = stashSnippet(entry);
        final images = entry.images;
        final files = entry.files.where((file) => !file.image).length;
        return MenuRow.custom(
          key: ObjectKey(entry),
          onTap: take,
          leading: Icon(
            LucideIcons.fileText,
            size: WsMetrics.iconMd,
            color: ws.textMuted,
          ),
          trailing: LiquidIconButton(
            icon: LucideIcons.x,
            tooltip: 'Delete stashed prompt',
            onPressed: () => stash.delete(entry),
          ),
          child: Row(
            spacing: WsMetrics.space3,
            children: [
              Expanded(
                child: Text(
                  snippet,
                  semanticsLabel: 'Restore stashed prompt: $snippet',
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                ),
              ),
              if (images > 0) count(LucideIcons.image, images),
              if (files > 0) count(LucideIcons.file, files),
              Text(
                formatAgo(entry.stashedMs, now),
                style: smallStyle(ws.textFaint),
              ),
            ],
          ),
        );
      },
      framed: true,
    );
  }
}

class StashBadge extends StatelessWidget {
  const StashBadge({super.key, required this.stash, required this.onTap});

  final ComposerStash stash;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final count = stash.entries.length;
    if (count == 0) return const SizedBox.shrink();
    return Align(
      alignment: Alignment.centerRight,
      child: Semantics(
        button: true,
        expanded: stash.open,
        label: stash.open
            ? 'Close stash'
            : 'Stashed prompts: $count. Open stash.',
        onTap: onTap,
        excludeSemantics: true,
        child: TextFieldTapRegion(
          child: InkWell(
            key: const Key('stash badge'),
            canRequestFocus: false,
            borderRadius: BorderRadius.circular(WsMetrics.radius),
            onTap: onTap,
            child: Padding(
              padding: const EdgeInsets.symmetric(
                horizontal: WsMetrics.space2,
                vertical: WsMetrics.space1,
              ),
              child: Row(
                mainAxisSize: MainAxisSize.min,
                spacing: WsMetrics.space2,
                children: [
                  Icon(
                    LucideIcons.bookmark,
                    size: WsMetrics.iconSm,
                    color: ws.textMuted,
                  ),
                  Text('Stash', style: smallStyle(ws.textMuted)),
                  Text('$count', style: smallStyle(ws.textFaint)),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }
}
