import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../controls.dart';
import '../format.dart';
import '../menu.dart';
import '../session/assistant_citation.dart';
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
  text = text.trim().replaceAll(RegExp(r'\s+'), ' ');
  if (text.isNotEmpty) {
    final letters = text.characters;
    return letters.length <= _snippetLength
        ? text
        : '${letters.take(_snippetLength).string.trimRight()}…';
  }
  final images = entry.files.where((file) => file.image).length;
  final files = entry.files.length - images;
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
    onTake: (index) => unawaited(restore(entries[index])),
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
      if (event is KeyDownEvent) unawaited(delete(entries[chosen]));
      return KeyEventResult.handled;
    }
    return picker.key(event);
  }

  void _refuse(String text) => _state.notify(NoticeLevel.error, text);

  Future<void> stash() async {
    if (_working) return;
    final drafts = _state.composerDrafts;
    final key = drafts.key;
    final attachments = drafts.attachments;
    final prompt = drafts.composer.text.trimRight();
    final items = attachments.unsent;
    if (prompt.isEmpty && items.isEmpty && attachments.settled) {
      if (entries.length == 1) return restore(entries.single);
      return toggle();
    }
    if (attachments.failed) {
      return _refuse(
        'Retry or remove failed file uploads before stashing this prompt',
      );
    }
    if (!attachments.settled) {
      return _refuse('Wait for file uploads before stashing this prompt');
    }
    if (_stash.full) {
      return _refuse(
        'The stash holds ${PromptStash.most} prompts. Restore or delete one '
        'to make room; the composer was left as-is.',
      );
    }
    _working = true;
    try {
      final entry = await _stash.add(prompt, [
        for (final item in items)
          (
            file: (name: item.name, image: item.image),
            bytes: await attachments.contentOf(item.key),
          ),
      ], _state.clock());
      final same =
          drafts.key == key &&
          drafts.composer.text.trimRight() == prompt &&
          listEquals(attachments.unsent, items);
      if (!same) {
        await _drop(entry);
        return;
      }
      close();
      write(TextEditingValue.empty);
      for (final item in items) {
        unawaited(attachments.remove(item.key));
      }
    } on Object catch (error) {
      _refuse('Could not stash this prompt: $error');
    } finally {
      _working = false;
    }
  }

  Future<void> restore(StashedPrompt entry) async {
    if (_working) return;
    _working = true;
    final drafts = _state.composerDrafts;
    final key = drafts.key;
    try {
      final files = await _stash.read(entry);
      if (drafts.key != key || !entries.contains(entry)) return;
      final refused = drafts.attachments.addAllOrNone(
        files,
        _state.composerEnvironment,
      );
      if (refused.isNotEmpty) return refused.forEach(_refuse);
      _stash.take(entry);
      close();
      final typed = drafts.composer.text.trimRight();
      if (entry.prompt.isNotEmpty) {
        write(
          textAtEnd(typed.isEmpty ? entry.prompt : '$typed\n\n${entry.prompt}'),
        );
      }
      await _stash.delete(entry);
    } on Object catch (error) {
      _refuse('Could not restore this prompt: $error');
    } finally {
      _working = false;
    }
  }

  Future<void> delete(StashedPrompt entry) async {
    await _drop(entry);
    if (entries.isEmpty) close();
  }

  Future<void> _drop(StashedPrompt entry) async {
    if (_stash.take(entry)) await _stash.delete(entry);
  }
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
        final images = entry.files.where((file) => file.image).length;
        final files = entry.files.length - images;
        return MenuRow.custom(
          key: ValueKey(entry.id),
          onTap: take,
          leading: Icon(
            LucideIcons.fileText,
            size: WsMetrics.iconMd,
            color: ws.textMuted,
          ),
          trailing: LiquidIconButton(
            icon: LucideIcons.x,
            tooltip: 'Delete stashed prompt',
            onPressed: () => unawaited(stash.delete(entry)),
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
