import 'dart:async';

import 'package:flutter/material.dart';

import '../rust/api/session.dart';
import '../session/session_state.dart';
import '../text.dart';
import 'composer_commands.dart';
import 'composer_trigger.dart';
import 'file_mentions.dart';
import 'mention_menu.dart';
import 'next_send.dart';
import 'rich_text/prompt_chips.dart';
import 'usage_limits_panel.dart';

const _model = 'model';
const _fork = 'fork';
const _own = {_model, _fork, sideCommand, byTheWayCommand};

class MentionOffers(
  final SessionState state, {
  required final VoidCallback onModel,
  required final UsageLimitsPanel usage,
  required final NextSend next,
  required final ValueGetter<bool> plainDraft,
}) extends Mentions {
  var _found = const <MentionChoice>[];
  String? _foundFor;
  var skills = const <String, String>{};
  Object? _skillsOf;
  var _lookups = 0;
  var _disposed = false;

  TextEditingController get _draft => state.composerDrafts.composer;

  void reset() {
    _lookups++;
    super.clear(_draft.text);
    _found = const [];
    _foundFor = null;
  }

  void write(TextEditingValue value) {
    ignore(value.text);
    writeText(_draft, value);
  }

  void learnSkills() {
    final from = (state.thread, state.thread.model.value?.instance);
    if (_skillsOf == from || !namesSkill(_draft.text)) return;
    _skillsOf = from;
    unawaited(_learnSkills(from));
  }

  Future<void> _learnSkills(Object from) async {
    BridgeCatalog? catalog;
    try {
      catalog = await state.thread.providerCatalog();
    } on Object {
      catalog = null;
    }
    if (_disposed || from != _skillsOf) return;
    if (catalog == null) _skillsOf = null;
    skills = {
      for (final skill in catalog?.skills ?? const <BridgeProviderSkill>[])
        skill.name: skill.description,
    };
    notifyListeners();
  }

  void forgetCatalog() {
    _skillsOf = null;
    if (_foundFor?.startsWith('@') != true) _foundFor = null;
  }

  @override
  void dispose() {
    _lookups++;
    _disposed = true;
    super.dispose();
  }

  void offer() {
    learnSkills();
    final value = _draft.value;
    follow(value);
    final trigger = state.thread.session == null ? null : this.trigger;
    final key = trigger == null ? null : '${trigger.sign}${trigger.query}';
    if (key != _foundFor) {
      _foundFor = key;
      _found = const [];
      if (trigger != null) unawaited(_find(trigger.sign, trigger.query));
    }
    if (trigger?.sign == '/' && atPromptStart(value.text, trigger!)) {
      usage.prefetch();
    }
    final choices = trigger == null
        ? const <MentionChoice>[]
        : _choices(trigger, first: atPromptStart(value.text, trigger));
    show(choices);
  }

  List<MentionChoice> _choices(ComposerTrigger trigger, {required bool first}) {
    final wanted = trigger.query.toLowerCase();
    return switch (trigger.sign) {
      '@' => [if (first) ..._agents(wanted), ..._found],
      '/' => [
        ..._builtIn(wanted, first: first),
        if (first)
          for (final found in _found)
            if (!(usage.offered && found.name == usageLimitsCommand) &&
                !(next.offersClear && found.name == clearCommand))
              found,
        if (first && usage.offered && usageLimitsCommand.contains(wanted))
          (
            name: usageLimitsCommand,
            detail: 'Show this provider’s usage limits',
            label: null,
            kind: .builtIn,
            icon: '',
          ),
      ],
      _ => _found,
    };
  }

  List<MentionChoice> _agents(String wanted) {
    final own = state.agents.hostedOf(state.thread);
    return [
      for (final hosted in state.agents.list.value)
        if (identical(hosted.host, state.thread.host) &&
            hosted.agent.named &&
            hosted != own &&
            matchesMention(wanted, hosted.name, hosted.title))
          (
            name: hosted.name,
            label: hosted.title,
            detail: hosted.title == hosted.name ? 'Agent' : hosted.name,
            kind: .agent,
            icon: hosted.agent.icon,
          ),
    ];
  }

  List<MentionChoice> _builtIn(String wanted, {required bool first}) {
    final aside = first && state.thread.sideChatRefusal == null;
    return [
      for (final (name, detail, offered) in [
        (sideCommand, 'Ask a side question in a new side chat', aside),
        (byTheWayCommand, 'Same as /side', aside),
        (_model, 'Switch response model for this thread', true),
        (
          _fork,
          'Fork from the last response',
          first &&
              state.thread.requests.value.isEmpty &&
              latestReplyTurn(state.thread) != null,
        ),
        (
          clearCommand,
          'Start a fresh session; earlier messages stay visible',
          first && next.offersClear,
        ),
      ])
        if (offered && name.contains(wanted))
          (name: name, detail: detail, label: null, kind: .builtIn, icon: ''),
    ];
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
                  kind: .file,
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
              : catalog.commands
                    .where((c) => !_own.contains(c.name))
                    .map((c) => (c.name, c.description, MentionKind.command)))
        if (name.toLowerCase().contains(wanted))
          (name: name, detail: detail, label: null, kind: kind, icon: ''),
    ];
  }

  void take(MentionChoice choice) {
    final trigger = this.trigger;
    if (trigger == null) return;
    void put(String text) =>
        write(withTriggerReplaced(_draft.value, trigger, text));
    if (choice.kind != .builtIn) {
      put(
        choice.kind == .file
            ? '${fileMention(choice.name)} '
            : '${choice.kind.sign}${choice.name} ',
      );
    } else if (choice.name == _fork) {
      forkLatest(state, clear: () => put(''));
    } else if (choice.name == sideCommand || choice.name == byTheWayCommand) {
      put('/${choice.name} ');
    } else if (choice.name == clearCommand) {
      put('');
      next.intent.startFresh();
    } else if (choice.name == usageLimitsCommand) {
      if (plainDraft()) {
        put('');
        unawaited(usage.open());
      } else {
        put('/$usageLimitsCommand ');
      }
    } else {
      put('');
      onModel();
    }
    offer();
  }

  KeyEventResult key(KeyEvent event) => handle(event, take);
}
