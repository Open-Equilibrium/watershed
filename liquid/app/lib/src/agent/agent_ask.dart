import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/semantics.dart';

import '../addressed_text.dart';
import '../after_build.dart';
import '../controls.dart';
import '../menu.dart';
import '../owns.dart';
import '../session/session_state.dart';
import '../text.dart' show messageOf;
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'read_delay.dart';

class const AskHead({
  required final SessionState state,
  required final String id,
  required final IconData icon,
  required final String title,
  required final String asker,
  final ThreadKey? thread,
  final int? askedMs,
}) {
  String? get threadTitle => switch (thread) {
    (:final environment?, :final thread) =>
      state.threadIn(environment, thread)?.thread.title,
    _ => null,
  };
}

mixin AskCard on Widget {
  AskHead get head;

  String get news => '';
}

mixin PlainAsk on AskCard, StatelessWidget {
  Listenable? get changes => null;

  AgentAsk ask(BuildContext context);

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: changes ?? .merge(const []),
    builder: (context, _) {
      final asked = ask(context);
      return AgentAskCard(head, asked, key: ValueKey(asked.standing));
    },
  );
}

class const AskAnswer(
  final String label,
  final FutureOr<String?> Function(BuildContext context) act, {
  final String? blocked,
  final String? meaning,
  final bool lasting = false,
  final String? spoken,
});

enum AskTone() {
  quiet,
  warning,
  danger,
}

class const AgentAsk({
  required final List<Widget> box,
  final bool readFirst = false,
  final String? then,
  final bool lasting = false,
  final AskAnswer? refusal,
  final AskAnswer? main,
  final AskAnswer? back,
  final List<AskAnswer> more = const [],
  final Object? about,
  final String? standing,
  final (AskTone, String)? note,
  final String? sending,
  final String? host,
  final Widget? field,
  final String? step,
});

class const AskList({
  super.key,
  required final String title,
  required final VoidCallback? onOpen,
  required super.child,
}) extends InheritedWidget {
  static AskList? of(BuildContext context) =>
      context.dependOnInheritedWidgetOfExactType<AskList>();

  @override
  bool updateShouldNotify(AskList old) =>
      old.title != title || (old.onOpen == null) != (onOpen == null);
}

class const AgentAskCard(final AskHead head, final AgentAsk ask, {super.key})
    extends StatefulWidget {
  static void submit(BuildContext context) {
    final card = context.findAncestorStateOfType<AgentAskCardState>()!;
    if (card.widget.ask.main case final main?) unawaited(card.answer(main));
  }

  @override
  State<AgentAskCard> createState() => AgentAskCardState();
}

class AgentAskCardState()
    extends State<AgentAskCard>
    with Owns, AutomaticKeepAliveClientMixin, ReadDelay {
  @override
  bool get needsDelay => _ask.readFirst;
  late final _main = own(FocusNode(debugLabel: 'answer an ask'));
  late final _refusal = own(FocusNode(debugLabel: 'refuse an ask'));
  bool _sending = false;
  bool _wasBusy = false;
  late String _meant;
  String? _failure;
  (FocusNode, String)? _held;

  AgentAsk get _ask => widget.ask;
  AskHead get _head => widget.head;
  bool get _busy => _sending || _ask.sending != null;
  bool get sending => _sending;

  String get _means => [
    _ask.refusal?.label,
    _ask.main?.label,
    _ask.main?.blocked,
    _ask.then,
    _ask.about,
    for (final option in _ask.more) option.label,
  ].join('\n');

  @override
  bool get wantKeepAlive => true;

  @override
  void initState() {
    super.initState();
    _meant = _means;
    afterBuild(() {
      if (AskList.of(context) != null) return;
      unawaited(
        SemanticsService.sendAnnouncement(
          View.of(context),
          '${_head.title}, ${_head.asker}',
          Directionality.of(context),
        ),
      );
    });
  }

  void byKey(AskAnswer given) {
    if (shownWhole(_main.context ?? context)) answer(given).ignore();
  }

  Future<void> answer(AskAnswer given) async {
    if (!mounted || _busy || given.blocked != null || needsDelay && !armed) {
      return;
    }
    final head = _head;
    for (final node in [_main, _refusal]) {
      if (node.hasFocus) _held = (node, _means);
    }
    final answered = given.act(context);
    if (answered is! Future<String?>) return;
    setState(() {
      _sending = true;
      _failure = null;
    });
    String? failure;
    try {
      failure = await answered;
    } on Object catch (error) {
      failure = messageOf(error);
    }
    if (mounted) {
      setState(() {
        _sending = false;
        _failure = failure;
      });
    }
    if (failure == null) return;
    await WidgetsBinding.instance.endOfFrame;
    if (mounted) return;
    head.state.notify(.error, '${head.threadTitle ?? head.asker}: $failure');
  }

  void _takeFocusBack() => afterBuild(() {
    if (_held case (final node, final means)
        when means == _means &&
            FocusManager.instance.primaryFocus is FocusScopeNode) {
      node.requestFocus();
    }
    _held = null;
  });

  @override
  void didUpdateWidget(AgentAskCard oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (_means == _meant) return;
    _meant = _means;
    _main.unfocus();
  }

  @override
  Widget build(BuildContext context) {
    super.build(context);
    if (_wasBusy && !_busy) _takeFocusBack();
    _wasBusy = _busy;
    final ws = context.ws;
    final list = AskList.of(context);
    final docked = _ask.field != null && list == null;
    Widget body({bool scrolls = false}) => Padding(
      padding: list == null
          ? const .all(WsMetrics.space4)
          : const .fromLTRB(
              WsMetrics.space4,
              0,
              WsMetrics.space4,
              WsMetrics.space4,
            ),
      child: Column(
        mainAxisSize: .min,
        crossAxisAlignment: .stretch,
        spacing: 10,
        children: [
          if (list?.title != _head.title || _ask.step != null)
            _header(docked: docked),
          scrolls
              ? Flexible(child: SingleChildScrollView(child: _box()))
              : _box(),
          if (_ask.then case final then?) _consequence(then),
          if (!docked) _footer(),
        ],
      ),
    );
    return Semantics(
      container: true,
      explicitChildNodes: true,
      label: '${_head.title} from ${_head.asker}',
      child: Material(
        type: .transparency,
        child: list != null
            ? body()
            : docked
            ? _docked(body)
            : DecoratedBox(
                decoration: roundedBox(ws.surface, border: ws.border),
                child: body(),
              ),
      ),
    );
  }

  Widget _docked(Widget Function({bool scrolls}) body) => LayoutBuilder(
    builder: (context, room) {
      final ws = context.ws;
      final short = room.maxHeight < 320;
      final above = Container(
        margin: const .symmetric(horizontal: WsMetrics.space4),
        decoration: dockedBox(ws, ws.surface),
        child: body(scrolls: !short),
      );
      return SingleChildScrollView(
        child: ConstrainedBox(
          constraints: short ? const BoxConstraints() : room,
          child: Column(
            mainAxisSize: .min,
            crossAxisAlignment: .stretch,
            children: [
              short ? above : Flexible(child: above),
              InputCard(
                composer: true,
                padding: const .all(WsMetrics.space4),
                child: Column(
                  crossAxisAlignment: .stretch,
                  spacing: WsMetrics.space4,
                  children: [_ask.field!, _footer(docked: true)],
                ),
              ),
            ],
          ),
        ),
      );
    },
  );

  Widget _header({required bool docked}) {
    final ws = context.ws;
    return Row(
      crossAxisAlignment: .start,
      spacing: WsMetrics.space3,
      children: [
        Padding(
          padding: const .only(top: 2),
          child: Icon(_head.icon, size: WsMetrics.iconMd, color: ws.warning),
        ),
        Expanded(
          child: Wrap(
            crossAxisAlignment: .center,
            spacing: WsMetrics.space3,
            children: [
              Text(_head.title, style: uiStyle(ws.text, WsMetrics.fwMedium)),
              Text(_head.asker, style: compactStyle(ws.textMuted)),
            ],
          ),
        ),
        if (_ask.step case final step?)
          Text(step, style: smallStyle(ws.textMuted)),
        if ((docked, _ask.refusal) case (true, final refusal?))
          FocusableButtons(
            child: LiquidIconButton(
              icon: LucideIcons.x,
              tooltip: refusal.spoken ?? refusal.label,
              onPressed: _busy ? null : () => unawaited(answer(refusal)),
              disabledReason: 'Sending…',
            ),
          ),
      ],
    );
  }

  Widget _box() => Container(
    padding: const .symmetric(horizontal: 10, vertical: WsMetrics.space3),
    decoration: roundedBox(context.ws.card, border: context.ws.border),
    child: DefaultTextStyle.merge(
      style: compactStyle(context.ws.text),
      child: AbsorbPointer(
        absorbing: _busy,
        child: Column(
          crossAxisAlignment: .stretch,
          spacing: WsMetrics.space3,
          children: [..._ask.box, if (AskList.of(context) != null) ?_ask.field],
        ),
      ),
    ),
  );

  Widget _consequence(String then) {
    final ws = context.ws;
    return Semantics(
      liveRegion: true,
      child: Row(
        crossAxisAlignment: .start,
        spacing: WsMetrics.space3,
        children: [
          if (_ask.lasting)
            Padding(
              padding: const .only(top: 2),
              child: Icon(
                LucideIcons.triangleAlert,
                size: WsMetrics.iconMd,
                color: ws.warning,
              ),
            ),
          Expanded(child: AddressedText(then, style: compactStyle(ws.text))),
        ],
      ),
    );
  }

  Widget? _status() {
    final ws = context.ws;
    final (tone, text) = switch (_ask) {
      AgentAsk(note: (.danger, final failure)) => (AskTone.danger, failure),
      _ when _failure != null => (AskTone.danger, _failure!),
      _ when _busy && !(ModalRoute.isCurrentOf(context) ?? true) => (
        AskTone.quiet,
        '',
      ),
      _ when _busy => (
        AskTone.quiet,
        _ask.sending ??
            (_ask.host == null ? 'Sending…' : 'Sending to ${_ask.host}…'),
      ),
      AgentAsk(:final note?) => note,
      _ => (AskTone.quiet, ''),
    };
    if (text.isEmpty) return null;
    return Semantics(
      liveRegion: true,
      child: Row(
        mainAxisSize: .min,
        spacing: WsMetrics.space3,
        children: [
          if (_busy)
            BusySign(child: SmallIcon(LucideIcons.loader, ws.textMuted)),
          Flexible(
            child: AddressedText(
              text,
              style: compactStyle(switch (tone) {
                .quiet => ws.textMuted,
                .warning => ws.warning,
                .danger => ws.danger,
              }),
            ),
          ),
        ],
      ),
    );
  }

  Widget _footer({bool docked = false}) {
    final AgentAsk(:refusal, :main, :back, :more) = _ask;
    final shown = [
      if (AskList.of(context)?.onOpen case final open?)
        GhostButton(label: 'Open thread', focusable: true, onPressed: open),
      ?_status(),
      FocusableButtons(
        key: ValueKey(_means),
        child: OverflowBar(
          overflowAlignment: .end,
          spacing: WsMetrics.space3,
          children: [
            if (refusal != null && !docked) _button(refusal, _refusal),
            if (back != null) _button(back, null),
            if (main != null) _button(main, _main, main: true),
            if (more.isNotEmpty)
              MenuButton<AskAnswer>(
                icon: LucideIcons.ellipsis,
                tooltip: 'More approval options',
                disabledReason: _busy ? 'Sending…' : null,
                end: true,
                onSelected: (chosen) => unawaited(answer(chosen)),
                entries: (choose) => [
                  for (final option in more)
                    MenuRow(
                      label: option.label,
                      icon: option.lasting ? LucideIcons.triangleAlert : null,
                      description: option.meaning,
                      wrap: true,
                      onTap: () => choose(option),
                    ),
                ],
              ),
          ],
        ),
      ),
    ];
    return OverflowBar(
      alignment: shown.length > 1 ? .spaceBetween : .end,
      overflowAlignment: .end,
      spacing: WsMetrics.space3,
      overflowSpacing: WsMetrics.space3,
      children: shown,
    );
  }

  Widget _button(AskAnswer given, FocusNode? focus, {bool main = false}) {
    final blocked = _busy ? 'Sending…' : given.blocked;
    final press = blocked == null ? () => unawaited(answer(given)) : null;
    return main
        ? PrimaryButton(
            label: given.label,
            focusNode: focus,
            semanticsLabel: given.spoken,
            disabledReason: blocked,
            onPressed: press,
          )
        : SecondaryButton(
            label: given.label,
            focusNode: focus,
            semanticsLabel: given.spoken,
            disabledReason: blocked,
            onPressed: press,
          );
  }
}

BoxDecoration dockedBox(WsPalette ws, Color fill) => BoxDecoration(
  color: fill,
  borderRadius: const .vertical(top: .circular(WsMetrics.radius)),
  border: Border(
    top: BorderSide(color: ws.border),
    left: BorderSide(color: ws.border),
    right: BorderSide(color: ws.border),
  ),
);

class const AskQuote(final String text, {super.key}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) =>
      Text('“$text”', style: compactStyle(context.ws.textMuted));
}

class const AskMuted(final String text, {super.key}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) =>
      AddressedText(text, style: compactStyle(context.ws.textMuted));
}

class const AskLine(
  final String text, {
  super.key,
  required final bool done,
  final String? code,
  final Widget? action,
}) extends StatelessWidget {
  AskLine.of(AskOutcome ended, {Key? key})
    : this(ended.text, key: key, done: ended.done, code: ended.code);

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Semantics(
      liveRegion: true,
      child: Row(
        spacing: WsMetrics.space3,
        children: [
          SmallIcon(done ? LucideIcons.check : LucideIcons.minus, ws.textMuted),
          Expanded(
            child: Text.rich(
              TextSpan(
                children: [
                  ...addressedSpans(context, text),
                  if (code case final code?)
                    TextSpan(
                      text: ' · $code',
                      style: monoStyle(context, color: ws.textMuted),
                    ),
                ],
              ),
              maxLines: 2,
              overflow: .ellipsis,
              style: compactStyle(ws.textMuted),
            ),
          ),
          if (action case final action?) FocusableButtons(child: action),
        ],
      ),
    );
  }
}
