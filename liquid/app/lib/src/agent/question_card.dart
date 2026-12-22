import 'dart:async';

import 'package:flutter/material.dart';

import '../after_build.dart';
import '../controls.dart';
import '../text.dart';
import '../rust/api/events.dart';
import '../rust/api/session.dart';
import '../session/pasted_keys.dart';
import '../session/session_state.dart';
import '../shortcuts/keymap.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'citation_text.dart';
import 'pasted_key_chips.dart';
import 'read_delay.dart';

const _advanceDelay = Duration(milliseconds: 200);

class QuestionCard extends StatefulWidget {
  const QuestionCard({super.key, required this.request, required this.thread});

  final BridgeRequest request;
  final ThreadSession thread;

  @override
  State<QuestionCard> createState() => _QuestionCardState();
}

class _QuestionCardState extends State<QuestionCard> with ReadDelay {
  int _index = 0;

  final _chosen = <String, List<String>>{};

  final _typed = <String, String>{};
  final _texts = <String, TextEditingController>{};
  final _keys = <String, PastedKeys>{};
  final _field = FocusNode(debugLabel: 'answer');
  final _card = FocusNode(debugLabel: 'question');
  Timer? _advance;

  List<BridgeQuestion> get _questions => widget.request.questions;
  BridgeQuestion get _question => _questions[_index];
  bool get _last => _index == _questions.length - 1;

  List<String> _values(BridgeQuestion question) {
    final typed = (_typed[question.id] ?? '').trim();
    return typed.isNotEmpty ? [typed] : _chosen[question.id] ?? const [];
  }

  bool _isTyped(BridgeQuestion question) =>
      (_typed[question.id] ?? '').trim().isNotEmpty;

  bool get _answered => _answers(_question);
  bool get _complete => _questions.every(_answers);

  bool _answers(BridgeQuestion question) =>
      _values(question).isNotEmpty && _keysOf(question).isEmpty;

  PastedKeys _keysOf(BridgeQuestion question) =>
      _keys.putIfAbsent(question.id, () => PastedKeys()..addListener(_changed));

  void _changed() {
    if (mounted) setState(() {});
  }

  late final _pastedKeys = PastedKeyFormatter(
    onKeys: (keys) => _keysOf(_question).add(keys),
    fillSecret: widget.thread.fillSecret,
  );

  void _write(BridgeQuestion question, String text) => setState(() {
    _typed[question.id] = text;
    replaceDraft(_textOf(question), textAtEnd(text));
  });

  Future<void> _secure(BridgeQuestion question) {
    final keys = _keysOf(question);
    _field.requestFocus();
    return widget.thread.secureKeys(
      keys,
      into: (files) {
        if (!mounted) return false;
        final typed = _typed[question.id] ?? '';
        final references = keys.secure(files, typed);
        if (references.isNotEmpty) {
          _write(question, withAppended(typed, references));
        }
        return true;
      },
    );
  }

  @override
  void initState() {
    super.initState();
    afterBuild(_card.requestFocus);
  }

  @override
  void dispose() {
    _advance?.cancel();
    final left = [for (final keys in _keys.values) ...keys.items];
    if (left.isNotEmpty) {
      final thread = widget.thread;
      WidgetsBinding.instance.addPostFrameCallback(
        (_) => thread.takeKeys(left),
      );
    }
    for (final text in _texts.values) {
      text.dispose();
    }
    _field.dispose();
    _card.dispose();
    super.dispose();
  }

  TextEditingController _textOf(BridgeQuestion question) => _texts.putIfAbsent(
    question.id,
    () => CitationText(text: _typed[question.id], onOpen: (_) {}),
  );

  void _go(int index) => setState(() {
    _advance?.cancel();
    _index = index;
  });

  void _pick(BridgeQuestion question, String label) {
    setState(() {
      final chosen = _chosen.putIfAbsent(question.id, () => []);
      if (!question.multiSelect) {
        chosen
          ..clear()
          ..add(label);
      } else if (!chosen.remove(label)) {
        chosen.add(label);
      }
    });
    if (question.multiSelect) return;
    _advance?.cancel();
    _advance = Timer(_advanceDelay, () {
      if (mounted) _primary();
    });
  }

  void _primary() {
    if (_last) {
      if (_complete) _send();
    } else if (_answered) {
      _go(_index + 1);
    }
  }

  void _send() {
    _advance?.cancel();
    decided(
      () => widget.thread.answer(widget.request, [
        for (final question in _questions)
          BridgeQuestionAnswer(
            question: question.id,
            values: _values(question),
            typed: _isTyped(question),
          ),
      ]),
    );
  }

  void _dismiss() {
    _advance?.cancel();
    decided(() => widget.thread.dismiss(widget.request));
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final keys = Keymap.of(context);
    final question = _question;
    final count = _questions.length;
    final ready = _last ? _complete : _answered;
    final pasted = _keysOf(question);
    final typed = _typed[question.id] ?? '';
    final label = !_last
        ? 'Next question'
        : count > 1
        ? 'Submit answers'
        : 'Submit answer';
    return CallbackShortcuts(
      bindings: keys.bind({
        Command.answer: () => decided(_primary),
        Command.dismissQuestion: _dismiss,
      }),
      child: Focus(
        focusNode: _card,
        onKeyEvent: skipHeld,
        child: InputCard(
          ring: ws.borderStrong,
          composer: true,
          padding: const EdgeInsets.all(WsMetrics.space4),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Row(
                children: [
                  Expanded(
                    child: Text(
                      question.header,
                      style: Theme.of(context).textTheme.labelMedium,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                    ),
                  ),
                  if (count > 1)
                    Text(
                      '${_index + 1}/$count',
                      style: smallStyle(ws.textFaint),
                    ),
                  const SizedBox(width: WsMetrics.space3),
                  LiquidIconButton(
                    icon: LucideIcons.x,
                    tooltip: 'Close',
                    onPressed: _dismiss,
                  ),
                ],
              ),
              const SizedBox(height: WsMetrics.space1),
              Expanded(
                child: SingleChildScrollView(
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    children: [
                      Text(
                        question.question,
                        style: Theme.of(context).textTheme.bodyMedium,
                      ),
                      for (final (index, option) in question.options.indexed)
                        _Option(
                          label: option,
                          description: index < question.descriptions.length
                              ? question.descriptions[index]
                              : null,
                          multi: question.multiSelect,
                          chosen:
                              _chosen[question.id]?.contains(option) ?? false,
                          onTap: () => decided(() => _pick(question, option)),
                        ),
                      if (question.custom)
                        composingField(
                          _textOf(question),
                          Focus(
                            canRequestFocus: false,
                            skipTraversal: true,
                            onKeyEvent: (_, event) =>
                                _pastedKeys.pastesPlain(event, _field)
                                ? KeyEventResult.handled
                                : KeyEventResult.ignored,
                            child: Actions(
                              actions: _pastedKeys.actions,
                              child: TextField(
                                key: const Key('answer'),
                                controller: _textOf(question),
                                focusNode: _field,
                                inputFormatters: [_pastedKeys],
                                onEditingComplete: () {},
                                onChanged: (value) =>
                                    setState(() => _typed[question.id] = value),
                                decoration: InputDecoration.collapsed(
                                  hintText: question.options.isEmpty
                                      ? 'Type your answer'
                                      : 'Type your own answer, or leave this blank to use the selected option',
                                  hintStyle: TextStyle(color: ws.textFaint),
                                ),
                              ),
                            ),
                          ),
                        ),
                      if (pasted.isNotEmpty)
                        Padding(
                          padding: const EdgeInsets.only(top: WsMetrics.space2),
                          child: PastedKeyChips(
                            keys: pasted,
                            draft: typed,
                            onDraft: (text) => _write(question, text),
                            field: _field,
                          ),
                        ),
                    ],
                  ),
                ),
              ),
              const SizedBox(height: WsMetrics.space2),
              Row(
                spacing: WsMetrics.space2,
                children: [
                  if (_index > 0)
                    SecondaryButton(
                      label: 'Previous',
                      onPressed: () => decided(() => _go(_index - 1)),
                    ),
                  if (pasted.isNotEmpty)
                    SecureKeysButton(
                      keys: pasted,
                      draft: typed,
                      onSecure: () => unawaited(_secure(question)),
                    ),
                  const Spacer(),
                  PrimaryButton(
                    label: label,
                    shortcut: keys.label(Command.answer),
                    onPressed: ready ? () => decided(_primary) : null,
                    disabledReason: pasted.isNotEmpty
                        ? pasted.sendRefusal(typed)!
                        : _last
                        ? 'Answer every question first'
                        : 'Answer this question first',
                  ),
                ],
              ),
            ],
          ),
        ),
      ),
    );
  }
}

class _Option extends StatelessWidget {
  const _Option({
    required this.label,
    required this.description,
    required this.multi,
    required this.chosen,
    required this.onTap,
  });

  final String label;
  final String? description;
  final bool multi;
  final bool chosen;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final text = description;
    return InkWell(
      onTap: onTap,
      borderRadius: BorderRadius.circular(WsMetrics.radius),
      child: Container(
        padding: const EdgeInsets.symmetric(
          horizontal: WsMetrics.space2,
          vertical: WsMetrics.space1,
        ),
        decoration: roundedBox(chosen ? ws.selected : null),
        child: Row(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Container(
              width: 14,
              height: 14,
              margin: const EdgeInsets.only(top: 2),
              decoration: BoxDecoration(
                shape: multi ? BoxShape.rectangle : BoxShape.circle,
                borderRadius: multi ? BorderRadius.circular(3) : null,
                color: chosen ? ws.accent : null,
                border: Border.all(color: ws.borderStrong),
              ),
              child: !chosen
                  ? null
                  : multi
                  ? Icon(LucideIcons.check, size: 10, color: ws.onAccent)
                  : Center(
                      child: Container(
                        width: 6,
                        height: 6,
                        decoration: BoxDecoration(
                          shape: BoxShape.circle,
                          color: ws.onAccent,
                        ),
                      ),
                    ),
            ),
            const SizedBox(width: WsMetrics.space3),
            Expanded(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text(
                    label,
                    style: const TextStyle(fontWeight: WsMetrics.fwMedium),
                  ),
                  if (text != null && text.isNotEmpty && text != label)
                    Text(text, style: smallStyle(ws.textMuted)),
                ],
              ),
            ),
          ],
        ),
      ),
    );
  }
}
