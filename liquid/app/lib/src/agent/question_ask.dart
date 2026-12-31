import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../after_build.dart';
import '../controls.dart' show shownWhole;
import '../owns.dart';
import '../pasted_keys/key_pastes.dart';
import '../pasted_keys/pasted_keys.dart';
import '../rust/api/events.dart';
import '../rust/api/session.dart';
import '../session/session_state.dart';
import '../shortcuts/keymap.dart';
import '../text.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'agent_ask.dart';
import 'ask_choice.dart';
import 'citation_text.dart';
import 'pasted_key_chips.dart';
import 'prompt_formatter.dart';
import 'read_delay.dart';
import 'thread_asks.dart';

const _advanceDelay = Duration(milliseconds: 200);

class QuestionAsk(
  final SessionState state,
  final ThreadSession thread,
  final BridgeRequest request,
) extends StatefulWidget with AskCard {
  this : super(key: ObjectKey(request));

  @override
  AskHead get head => headOf(0);

  AskHead headOf(int at) {
    final header = request.questions.elementAtOrNull(at)?.header ?? '';
    return thread.headed(
      state,
      request.id,
      LucideIcons.messageCircleQuestion,
      header.isEmpty ? 'Question' : header,
    );
  }

  @override
  State<QuestionAsk> createState() => _QuestionAskState();
}

class _QuestionAskState() extends State<QuestionAsk> with ReadDelay, Owns {
  int _index = 0;
  bool _done = false;
  final _chosen = <String, List<String>>{};
  final _typed = <String, String>{};
  final _texts = <String, TextEditingController>{};
  final _keys = <String, PastedKeys>{};
  final _card = GlobalKey<AgentAskCardState>();
  late final _field = own(FocusNode(debugLabel: 'answer'));
  late final _around = own(FocusNode(debugLabel: 'question'));
  late var _rows = _newRows();
  Timer? _advance;

  late final VoidCallback _keep;

  List<GlobalKey> _newRows() => [
    for (final _ in _question.options) GlobalKey(),
  ];

  List<BridgeQuestion> get _questions => widget.request.questions;
  BridgeQuestion get _question => _questions[_index];
  bool get _last => _index == _questions.length - 1;

  List<String> _values(BridgeQuestion question) {
    final typed = (_typed[question.id] ?? '').trim();
    return typed.isNotEmpty ? [typed] : _chosen[question.id] ?? const [];
  }

  bool _answers(BridgeQuestion question) =>
      _values(question).isNotEmpty && _keysOf(question).isEmpty;

  PastedKeys _keysOf(BridgeQuestion question) =>
      _keys.putIfAbsent(question.id, () => PastedKeys()..addListener(_changed));

  void _changed() {
    if (mounted) setState(() {});
  }

  late final _pastedKeys = PromptFormatter(
    onKeys: (keys) => _keysOf(_question).add(keys),
    fillSecret: widget.thread.fillSecret,
  );

  void _type(BridgeQuestion question, String text) {
    _advance?.cancel();
    setState(() {
      _typed[question.id] = text;
      if (text.trim().isNotEmpty) _chosen.remove(question.id);
    });
  }

  void _write(BridgeQuestion question, String text) {
    _type(question, text);
    writeText(_textOf(question), textAtEnd(text));
  }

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
    final QuestionAsk(:state, :thread, :request) = widget;
    _keep = () {
      final typed = [
        for (final question in request.questions)
          if (_typed[question.id]?.trim() case final text? when text.isNotEmpty)
            text,
      ].join('\n\n');
      if (typed.isEmpty) return;
      state.composerDrafts.merge(draftOfThread(thread.key), typed);
    };
    afterBuild(() {
      if (AskList.of(context) == null) _around.requestFocus();
    });
  }

  @override
  void dispose() {
    _advance?.cancel();
    final thread = widget.thread;
    final pasted = [for (final keys in _keys.values) ...keys.items];
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (pasted.isNotEmpty) thread.takeKeys(pasted);
      if (!_done) _keep();
    });
    super.dispose();
  }

  TextEditingController _textOf(BridgeQuestion question) => _texts.putIfAbsent(
    question.id,
    () => own(CitationText(text: _typed[question.id], onOpen: (_) {})),
  );

  String? _go(int index) {
    _advance?.cancel();
    setState(() {
      _index = index;
      _rows = _newRows();
    });
    arm();
    _around.requestFocus();
    return null;
  }

  void _pick(BridgeQuestion question, String label) {
    if (_card.currentState?.sending ?? false) return;
    final unsent = (_typed[question.id] ?? '').trim();
    if (unsent.isNotEmpty) {
      final QuestionAsk(:state, :thread) = widget;
      state.composerDrafts.merge(draftOfThread(thread.key), unsent);
      _write(question, '');
    }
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
    _advance = Timer(
      _advanceDelay,
      () => _card.currentState?.answer(_main).ignore(),
    );
  }

  Future<String?> _finish(Future<String?> Function() send) async {
    _advance?.cancel();
    _done = true;
    final failure = await send();
    _done = failure == null;
    if (!_done && !mounted) _keep();
    return failure;
  }

  Future<String?> _send(BuildContext _) => _finish(
    () => widget.thread.answer(widget.request, [
      for (final question in _questions)
        BridgeQuestionAnswer(
          question: question.id,
          values: _values(question),
          typed: (_typed[question.id] ?? '').trim().isNotEmpty,
        ),
    ]),
  );

  AskAnswer get _main {
    final pasted = _keysOf(_question);
    final typed = _typed[_question.id] ?? '';
    final ready = _last ? _questions.every(_answers) : _answers(_question);
    final blocked = ready
        ? null
        : pasted.isNotEmpty
        ? pasted.sendRefusal(typed)
        : _last
        ? 'Answer every question first'
        : 'Answer this question first';
    return _last
        ? AskAnswer(
            _questions.length > 1 ? 'Submit answers' : 'Submit answer',
            _send,
            blocked: blocked,
          )
        : AskAnswer('Next question', (_) => _go(_index + 1), blocked: blocked);
  }

  late final _dismiss = AskAnswer(
    'Dismiss',
    spoken: 'Dismiss question without answering',
    (_) => _finish(() => widget.thread.dismiss(widget.request)),
  );

  KeyEventResult _key(FocusNode node, KeyEvent event) {
    if (skipHeld(node, event) == .handled) return .handled;
    if ((_around.hasPrimaryFocus || _field.hasFocus) &&
        Keymap.of(context).pressed(event, .answer)) {
      decided(() => _card.currentState?.byKey(_main));
      return .handled;
    }
    final keyboard = HardwareKeyboard.instance;
    final digit =
        event.physicalKey.usbHidUsage - PhysicalKeyboardKey.digit1.usbHidUsage;
    if (event is KeyUpEvent ||
        digit < 0 ||
        digit > 8 ||
        digit >= _rows.length ||
        keyboard.isShiftPressed ||
        keyboard.isControlPressed ||
        keyboard.isMetaPressed ||
        keyboard.isAltPressed != _field.hasFocus) {
      return .ignored;
    }
    if (event is KeyDownEvent) {
      decided(() {
        if (shownWhole(_rows[digit].currentContext!)) {
          _pick(_question, _question.options[digit]);
        }
      });
    }
    return .handled;
  }

  @override
  Widget build(BuildContext context) {
    final QuestionAsk(:state, :thread) = widget;
    final question = _question;
    final count = _questions.length;
    return CallbackShortcuts(
      bindings: Keymap.of(context).bind({
        .dismissQuestion: () =>
            decided(() => _card.currentState?.byKey(_dismiss)),
      }),
      child: Focus(
        focusNode: _around,
        onKeyEvent: _key,
        child: AgentAskCard(
          key: _card,
          widget.headOf(_index),
          AgentAsk(
            about: _index,
            host: state.hostNameOf(thread.address),
            step: count > 1 ? '${_index + 1}/$count' : null,
            box: [
              Text(question.question),
              AskChoices(
                label: question.question,
                multi: question.multiSelect,
                choices: [
                  for (final (index, option) in question.options.indexed)
                    (
                      row: _rows[index],
                      label: option,
                      meaning: question.descriptions.elementAtOrNull(index),
                      chosen: _chosen[question.id]?.contains(option) ?? false,
                      onTap: () => decided(() => _pick(question, option)),
                    ),
                ],
              ),
            ],
            then: count == 1
                ? 'The agent goes on with your answer.'
                : 'The agent goes on once ${switch (count) {
                    2 => 'both',
                    3 => 'all three',
                    4 => 'all four',
                    _ => 'all $count',
                  }} are answered.',
            field: _answerField(question),
            refusal: _dismiss,
            back: _index == 0
                ? null
                : AskAnswer('Previous', (_) => _go(_index - 1)),
            main: _main,
          ),
        ),
      ),
    );
  }

  Widget _answerField(BridgeQuestion question) {
    if (!question.custom) return const SizedBox.shrink();
    final pasted = _keysOf(question);
    final typed = _typed[question.id] ?? '';
    return Column(
      crossAxisAlignment: .stretch,
      spacing: WsMetrics.space2,
      children: [
        composingField(
          _textOf(question),
          KeyPastes(
            keys: _pastedKeys,
            child: TextField(
              key: const Key('answer'),
              controller: _textOf(question),
              focusNode: _field,
              minLines: 1,
              maxLines: 6,
              inputFormatters: [_pastedKeys],
              contextMenuBuilder: _pastedKeys.menu,
              onEditingComplete: () {},
              onChanged: (value) => _type(question, value),
              decoration: .collapsed(
                hintText: question.options.isEmpty
                    ? 'Type your answer'
                    : 'Type your own answer, or leave this blank to use the '
                          'selected option',
                hintStyle: TextStyle(color: context.ws.textFaint),
              ),
            ),
          ),
        ),
        if (pasted.isNotEmpty) ...[
          PastedKeyChips(
            keys: pasted,
            draft: typed,
            onDraft: (text) => _write(question, text),
            field: _field,
          ),
          Align(
            alignment: .centerLeft,
            child: SecureKeysButton(
              keys: pasted,
              draft: typed,
              onSecure: () => unawaited(_secure(question)),
            ),
          ),
        ],
      ],
    );
  }
}
