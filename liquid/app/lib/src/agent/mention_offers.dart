import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../menu.dart';
import '../session/session_state.dart';
import '../text.dart';
import 'citation_text.dart';
import 'mention_menu.dart';

class MentionOffers extends ChangeNotifier {
  MentionOffers(this.state);

  final SessionState state;
  final menu = OverlayPortalController();
  var choices = const <MentionChoice>[];
  var chosen = 0;
  var _found = const <MentionChoice>[];
  String? _foundFor;
  String? _dismissedFor;
  var _lookups = 0;

  void reset() {
    _lookups++;
    if (menu.isShowing) menu.hide();
    choices = const [];
    chosen = 0;
    _found = const [];
    _foundFor = null;
    _dismissedFor = null;
  }

  void forgetCatalog() {
    if (_foundFor?.startsWith('@') != true) _foundFor = null;
  }

  void choose(int index) {
    chosen = index;
    notifyListeners();
  }

  @override
  void dispose() {
    _lookups++;
    super.dispose();
  }

  void offer() {
    final value = state.composerDrafts.composer.value;
    final mention = mentionOf(value);
    final key = mention == null || state.thread.session == null
        ? null
        : '${mention.trigger}${mention.query}';
    if (key != _foundFor) {
      _foundFor = key;
      _found = const [];
      if (mention != null && key != null) {
        unawaited(_find(mention.trigger, mention.query));
      }
    }
    final own = state.agents.hostedOf(state.thread);
    final choices = value.text == _dismissedFor || state.thread.session == null
        ? const <MentionChoice>[]
        : [
            ...mentionChoices(
              value,
              agents: [
                for (final hosted in state.agents.list.value)
                  if (identical(hosted.host, state.thread.host) &&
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
    if (choices.isEmpty && this.choices.isEmpty) return;
    if (!listEquals(choices, this.choices)) chosen = 0;
    this.choices = choices;
    notifyListeners();
    choices.isEmpty ? menu.hide() : menu.show();
  }

  Future<void> _find(String trigger, String query) async {
    final lookups = _lookups;
    final List<MentionChoice> found;
    try {
      found = trigger == '@'
          ? [
              for (final entry
                  in await state.thread.git.value.backend.searchEntries(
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
    if (lookups != _lookups || '$trigger$query' != _foundFor) return;
    _found = found;
    offer();
  }

  Future<List<MentionChoice>> _catalogChoices(
    String trigger,
    String query,
  ) async {
    final catalog = await state.thread.providerCatalog();
    if (catalog == null) return const [];
    final wanted = query.toLowerCase();
    return [
      for (final (name, detail, kind)
          in trigger == r'$'
              ? catalog.skills.map(
                  (s) => (s.name, s.description, MentionKind.skill),
                )
              : catalog.commands.map(
                  (c) => (c.name, c.description, MentionKind.command),
                ))
        if (name.toLowerCase().contains(wanted))
          (name: name, detail: detail, label: null, kind: kind, icon: ''),
    ];
  }

  void take(MentionChoice choice) {
    final text =
        '${switch (choice.kind) {
          MentionKind.skill => r'$',
          MentionKind.command => '/',
          _ => '@',
        }}${choice.name} ';
    replaceDraft(state.composerDrafts.composer, textAtEnd(text));
  }

  KeyEventResult key(KeyEvent event) {
    if (!menu.isShowing || event is KeyUpEvent) return KeyEventResult.ignored;
    if (event.logicalKey == LogicalKeyboardKey.tab) {
      take(choices[chosen]);
      return KeyEventResult.handled;
    }
    if (event.logicalKey == LogicalKeyboardKey.escape) {
      _dismissedFor = state.composerDrafts.composer.text;
      offer();
      return KeyEventResult.handled;
    }
    return Picker(
      count: choices.length,
      chosen: chosen,
      onChoose: choose,
      onTake: (index) => take(choices[index]),
    ).key(event);
  }
}
