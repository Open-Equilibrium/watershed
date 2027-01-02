import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../agent/agents_section.dart' show agentFace;
import '../comment_field.dart';
import '../controls.dart';
import '../format.dart';
import '../links/thread_link.dart';
import '../menu.dart';
import '../rust/api/comment.dart';
import '../rust/api/database.dart';
import '../rust/api/workspace.dart';
import '../session/agents_state.dart' show HostAgent;
import '../shortcuts/keymap.dart' show shownKeys;
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'cell_values.dart' show linksValue;
import 'comment_mentions.dart';
import 'follow.dart';
import 'history_words.dart' show actorName, agentName;
import 'open_aside.dart';
import 'page_icon.dart';
import 'section/section_editor.dart' show SectionMarkdown;
import 'workspace_state.dart';
import '../owns.dart';
import 'writing_mentions.dart';
import 'lookup.dart';

part 'linked_from.dart';

const _avatar = 28.0;
const _answerIndent = 36.0;
const _loadedAtOnce = 500;

typedef CommentRequest = ({
  String draft,
  String initial,
  Future<String?> denial,
  (String, String, List<(String, bool)>) Function() quote,
  bool Function() current,
});

class PageComments(
  final WorkspaceState state,
  final String page, {
  final bool closed = false,
}) extends ChangeNotifier {
  this {
    _changes =
        follow(
          state.workspace,
          BridgeResource(kind: .comments, page: page),
        ).listen((change) {
          final standing = _seen.announced == null;
          _seen.heard(change.seq);
          if (standing) {
            _seen.shows(change.seq);
          } else if (_writes == 0 && !_seen.current) {
            unawaited(read());
          }
        }, onError: _failed);
    unawaited(read());
  }

  void Function(String view, String mark)? onQuote;
  VoidCallback? onEnter;
  CommentRequest? _question;
  final writing = FocusNode(debugLabel: 'Write a comment');
  final heading = GlobalKey(debugLabel: 'Comments');
  final composer = GlobalKey(debugLabel: 'New comment');

  List<BridgeComment> _all = const [];
  int open = 0;
  int resolved = 0;
  bool loaded = false;
  String? found;
  final foundAt = GlobalKey(debugLabel: 'Found comment');
  String? answered;
  String? edited;
  late final StreamSubscription<BridgeChange> _changes;
  final _seen = SeenChanges();
  var _writes = 0;
  var _reads = 0;
  var _disposed = false;

  var _entered = false;
  var _focused = false;
  var _pressed = false;

  bool get visible =>
      open > 0 ||
      showsResolved ||
      _writtenIn != null ||
      (closed ? resolved > 0 : _question != null || _entered || _started);

  bool get _started => state.commentDrafts.containsKey(_draft);
  String get _draft => 'page $page';

  void enter([CommentRequest? question]) {
    _question = question;
    _entered = true;
    writing.requestFocus();
    onEnter?.call();
    notifyListeners();
  }

  void _leave(CommentRequest? question, {bool back = true}) {
    if (_disposed || question == null || _question != question) return;
    _question = null;
    _entered = false;
    notifyListeners();
    if (back) {
      final (view, mark, _) = question.quote();
      onQuote?.call(view, mark);
    }
  }

  void attend({bool? focused, bool? pressed}) {
    _focused = focused ?? _focused;
    _pressed = pressed ?? _pressed;
    final entered = writing.hasFocus || (_focused || _pressed) && _entered;
    if (entered == _entered) return;
    _entered = entered;
    notifyListeners();
  }

  void focusMoved(bool focused) {
    final app = WidgetsBinding.instance.lifecycleState ?? .resumed;
    if (focused || app == .resumed) attend(focused: focused);
  }

  KeyEventResult onKey(FocusNode _, KeyEvent event) {
    if (event is! KeyDownEvent ||
        event.logicalKey != .escape ||
        !writing.hasFocus ||
        _started) {
      return .ignored;
    }
    writing.unfocus(disposition: .previouslyFocusedChild);
    return .handled;
  }

  bool get showsResolved => _showsResolved && resolved > 0;
  var _showsResolved = false;

  List<BridgeComment> get shown {
    final writtenIn = _writtenIn;
    return [
      for (final comment in _all)
        if (showsResolved ||
            !comment.resolved ||
            (comment.answers ?? comment.id) == writtenIn)
          comment,
    ];
  }

  String? get _writtenIn {
    final id = answered ?? edited;
    final comment = _all.where((known) => known.id == id).firstOrNull;
    return comment?.answers ?? comment?.id;
  }

  Future<void> read() async {
    final read = ++_reads;
    final announced = _writes == 0 ? _seen.announced : null;
    if (state.unsaved.holds(page)) {
      loaded = true;
      return;
    }
    try {
      final all = <BridgeComment>[];
      BridgeComments? part;
      do {
        part = (await state.read(
          query(.comments, page: page, start: all.length, limit: _loadedAtOnce),
        )).comments;
        if (_disposed || read != _reads) return;
        all.addAll(part?.comments ?? const []);
      } while (part?.comments.length == _loadedAtOnce);
      _seen.shows(announced);
      _all = all;
      loaded = true;
      open = part?.open.toInt() ?? 0;
      resolved = part?.resolved.toInt() ?? 0;
      notifyListeners();
    } on Object catch (error) {
      if (read != _reads) return;
      _seen.forget();
      _failed(error);
    }
  }

  void _failed(Object error) {
    if (!_disposed) state.readFailed(error);
  }

  void toggleResolved() {
    _showsResolved = !showsResolved;
    notifyListeners();
  }

  bool find(String comment) {
    final wanted = _all.where((known) => known.id == comment).firstOrNull;
    if (wanted == null) return false;
    found = comment;
    if (wanted.resolved) _showsResolved = true;
    notifyListeners();
    return true;
  }

  void answer(String? comment) {
    answered = comment;
    edited = null;
    notifyListeners();
  }

  void edit(String? comment) {
    edited = comment;
    answered = null;
    notifyListeners();
  }

  Future<bool> write(BridgeMutation change) =>
      _write(() => state.apply(change));

  Future<bool> _write(Future<BridgeApplied> Function() change) async {
    _writes++;
    var stored = false;
    try {
      _seen.wrote(await change());
      stored = true;
    } on Object catch (error) {
      state.report('Liquid did not change the comments: $error');
    } finally {
      _writes--;
    }
    if (!_disposed && (stored || !_seen.current)) await read();
    return stored;
  }

  Future<bool> add(String text, {String? to}) async {
    final question = to == null ? _question : null;
    final sent = await _write(() async {
      if (mentionedNames(text: text).isNotEmpty) {
        await state.rowAgents?.known.save();
      }
      if (state.unsaved.holds(page)) await state.unsaved.store(page);
      if (question != null && !question.current()) {
        throw StateError('The name changed');
      }
      return state.edited(
        state.workspace.mention(
          page: page,
          text: text,
          answers: to,
          quote: question?.quote(),
        ),
      );
    });
    if (sent && to == null && question == null && !_disposed) onEnter?.call();
    if (sent) _leave(question);
    return sent;
  }

  bool answeredBy(String agent, BridgeComment comment) {
    final top = comment.answers ?? comment.id;
    return _all.any(
      (known) =>
          known.answers == top &&
          known.at >= comment.at &&
          known.author.id == agent,
    );
  }

  Future<bool> change(String comment, String text) =>
      write(mutation(.editComment, page: page, comment: comment, text: text));

  Future<void> resolve(BridgeComment comment) => write(
    mutation(
      .resolveComment,
      page: page,
      comment: comment.id,
      on: !comment.resolved,
    ),
  );

  Future<void> delete(String comment) =>
      write(mutation(.deleteComment, page: page, comment: comment));

  @override
  void dispose() {
    _disposed = true;
    unawaited(_changes.cancel());
    writing.dispose();
    super.dispose();
  }
}

class const CommentCount(final int count, {super.key, final double size = 12})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final color = context.ws.textFaint;
    final label = plural(count, 'open comment');
    return Tooltip(
      message: label,
      excludeFromSemantics: true,
      child: Semantics(
        label: label,
        excludeSemantics: true,
        child: Row(
          mainAxisSize: .min,
          children: [
            Icon(LucideIcons.messageCircle, size: size, color: color),
            const SizedBox(width: 2),
            Text('$count', style: smallStyle(color)),
          ],
        ),
      ),
    );
  }
}

class const CommentsButton(final PageComments comments, {super.key})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: comments,
    builder: (context, _) => Row(
      mainAxisSize: .min,
      children: [
        LiquidIconButton(
          key: const Key('go to comments'),
          icon: LucideIcons.messageCircle,
          tooltip: comments.visible
              ? 'Go to the comments'
              : 'Open the comments',
          semanticsLabel: comments.open == 0
              ? null
              : 'Go to the comments, ${comments.open} open',
          onPressed: comments.enter,
        ),
        if (comments.open > 0)
          ExcludeSemantics(
            child: Text(
              '${comments.open}',
              key: const Key('comments in header'),
              style: smallStyle(context.ws.textMuted),
            ),
          ),
      ],
    ),
  );
}

Widget _passage(
  BuildContext context,
  WorkspaceState state,
  List<(String, bool)> runs,
) {
  final ws = context.ws;
  String showPart((String, bool) run) {
    final (text, page) = run;
    if (!page) return text;
    if (text.isEmpty) return 'hidden';
    return state.areaOfPage(text) == null
        ? 'deleted'
        : titled(state.titleOf(text));
  }

  Widget show() {
    final text = runs.map(showPart).join().characters.take(200);
    return Text('“$text”', style: uiStyle(ws.textMuted));
  }

  if (!runs.any((r) => r.$2)) return show();
  return withPageTitles(state, (_, _) => show());
}

class const CommentsSliver({
  super.key,
  required final PageComments comments,
  required final List<HostAgent> agents,
  required final Widget Function(Widget child) column,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: comments,
    builder: (context, _) {
      final shown = comments.shown;
      final answered = comments.answered;
      final last = shown.lastIndexWhere(
        (comment) => (comment.answers ?? comment.id) == answered,
      );
      final entries = <(String, BridgeComment?)>[
        for (final (at, comment) in shown.indexed) ...[
          (comment.id, comment),
          if (at == last) ('answer $answered', null),
        ],
      ];
      return SliverMainAxisGroup(
        slivers: [
          if (!comments.closed) _LinkedFrom(this),
          if (comments.visible)
            SliverToBoxAdapter(
              child: column(
                _Heading(
                  key: comments.heading,
                  label: 'Comments',
                  count: comments.open,
                  counted: '${comments.open} open',
                  trailing: comments.resolved == 0
                      ? null
                      : GhostButton(
                          key: const Key('resolved comments'),
                          label: comments.showsResolved
                              ? 'Hide resolved'
                              : '${comments.resolved} resolved',
                          onPressed: comments.toggleResolved,
                        ),
                ),
              ),
            ),
          SliverList.builder(
            itemCount: entries.length,
            findChildIndexCallback: (key) {
              final at = entries.indexWhere(
                (entry) => entry.$1 == (key as ValueKey<String>).value,
              );
              return at < 0 ? null : at;
            },
            itemBuilder: (context, index) {
              final (id, comment) = entries[index];
              return KeyedSubtree(
                key: ValueKey(id),
                child: column(
                  comment == null
                      ? _answerBox(answered!)
                      : _CommentView(
                          key: comment.id == comments.found
                              ? comments.foundAt
                              : null,
                          comments: comments,
                          comment: comment,
                          agents: agents,
                        ),
                ),
              );
            },
          ),
          if (comments.visible && !comments.closed)
            SliverToBoxAdapter(
              key: comments.composer,
              child: column(_composer()),
            ),
        ],
      );
    },
  );

  Widget _answerBox(String top) => Padding(
    padding: const .only(left: _answerIndent, bottom: WsMetrics.space3),
    child: CommentBox(
      state: comments.state,
      draft: 'answer $top',
      hint: 'Write an answer…',
      send: 'Answer',
      autofocus: true,
      onCancel: () => comments.answer(null),
      onSend: (text) async {
        final sent = await comments.add(text, to: top);
        if (sent) comments.answer(null);
        return sent;
      },
    ),
  );

  Widget _composer() {
    final question = comments._question;
    final initial = question?.initial ?? '';
    final draft = question?.draft ?? comments._draft;
    return FutureBuilder(
      key: ValueKey(draft),
      future: question?.denial,
      builder: (context, result) {
        final reason = result.hasError
            ? 'Could not check the Role'
            : result.data;
        final field = CommentBox(
          key: const Key('write comment'),
          state: comments.state,
          draft: draft,
          initial: initial,
          hint: shownKeys('Write a comment… ⌘Enter to send'),
          send: 'Comment',
          focusNode: comments.writing,
          onCancel: question == null ? null : () => comments._leave(question),
          canSend: question == null
              ? null
              : (text) =>
                    result.connectionState == ConnectionState.done &&
                    reason == null &&
                    text.startsWith(initial) &&
                    text.length > initial.length,
          onSend: comments.add,
        );
        if (question == null) return field;
        final runs = question.quote().$3;
        return TapRegion(
          groupId: draft,
          onTapOutside: (_) => comments._leave(question, back: false),
          child: Column(
            crossAxisAlignment: .stretch,
            spacing: WsMetrics.space1,
            children: [
              if (runs.isNotEmpty) _passage(context, comments.state, runs),
              field,
              if (reason != null)
                Text(reason, style: smallStyle(context.ws.textMuted)),
            ],
          ),
        );
      },
    );
  }
}

class const _Heading({
  super.key,
  required final String label,
  required final int count,
  final String? counted,
  final bool open = false,
  final VoidCallback? onFold,
  final Widget? trailing,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Container(
      padding: const .only(top: WsMetrics.space4),
      margin: const .only(bottom: WsMetrics.space3),
      decoration: BoxDecoration(
        border: Border(top: BorderSide(color: ws.border)),
      ),
      child: Row(
        children: [
          Semantics(
            header: true,
            button: onFold != null,
            expanded: onFold == null ? null : open,
            child: InkWell(
              onTap: onFold,
              child: Row(
                mainAxisSize: .min,
                spacing: WsMetrics.space2,
                children: [
                  Text(label, style: uiStyle(ws.text, WsMetrics.fwSemibold)),
                  if (count > 0)
                    Text(
                      '$count',
                      key: counted == null ? null : const Key('open comments'),
                      semanticsLabel: counted,
                      style: uiStyle(ws.textFaint),
                    ),
                  if (onFold != null)
                    Icon(
                      open ? LucideIcons.chevronDown : LucideIcons.chevronRight,
                      color: ws.textFaint,
                      size: WsMetrics.iconSm,
                    ),
                ],
              ),
            ),
          ),
          const Spacer(),
          ?trailing,
        ],
      ),
    );
  }
}

class const _CommentView({
  super.key,
  required final PageComments comments,
  required final BridgeComment comment,
  required final List<HostAgent> agents,
}) extends StatefulWidget {
  @override
  State<_CommentView> createState() => _CommentViewState();
}

class _CommentViewState() extends State<_CommentView> {
  var _hovered = false;
  var _focused = false;
  var _menuOpen = false;

  bool get _mine => widget.comment.author.kind == .person;

  String? get _thread => switch (widget.comment) {
    BridgeComment(:final host?, :final thread?) => threadLinkOf((
      environment: host,
      thread: thread,
      message: null,
    )),
    _ => null,
  };

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final BridgeComment(:id, :author, :answers, :text) = widget.comment;
    final comments = widget.comments;
    final state = comments.state;
    final (name, color, icon) = switch (author.kind) {
      .person => ('You', ws.person, LucideIcons.user),
      .agent => (
        agentName(state, author, widget.agents),
        author.id == state.builtInAgent ? ws.tide : ws.text,
        LucideIcons.bot,
      ),
      .automation => (
        actorName(state, author, widget.agents),
        ws.text,
        LucideIcons.zap,
      ),
    };
    final at = DateTime.fromMillisecondsSinceEpoch(widget.comment.at.toInt());
    final notes = [
      if (widget.comment.edited) 'edited',
      if (widget.comment.resolved && answers == null) 'resolved',
    ];
    return Container(
      margin: .only(
        left: answers == null ? 0 : _answerIndent,
        bottom: WsMetrics.space3,
      ),
      decoration: comments.found == id ? roundedBox(ws.selected) : null,
      child: MouseRegion(
        onEnter: (_) => setState(() => _hovered = true),
        onExit: (_) => setState(() => _hovered = false),
        child: Focus(
          canRequestFocus: false,
          skipTraversal: true,
          onFocusChange: (focused) => setState(() => _focused = focused),
          child: Row(
            crossAxisAlignment: .start,
            children: [
              ExcludeSemantics(
                child:
                    agentFace(widget.agents, author.id, size: _avatar) ??
                    Container(
                      width: _avatar,
                      height: _avatar,
                      decoration: BoxDecoration(
                        color: ws.surface,
                        shape: .circle,
                        border: .all(color: ws.border),
                      ),
                      child: SmallIcon(icon, color),
                    ),
              ),
              const SizedBox(width: WsMetrics.space2),
              Expanded(
                child: Column(
                  crossAxisAlignment: .stretch,
                  children: [
                    SizedBox(
                      height: _avatar,
                      child: Stack(
                        alignment: .centerStart,
                        children: [
                          Row(
                            children: [
                              Flexible(
                                child: OneLine(
                                  name,
                                  uiStyle(color, WsMetrics.fwSemibold),
                                ),
                              ),
                              const SizedBox(width: WsMetrics.space2),
                              Tooltip(
                                message: formatFullTime(at),
                                child: Text(
                                  [
                                    formatDayAware(at, .now()),
                                    ...notes,
                                  ].join(' · '),
                                  style: smallStyle(ws.textFaint),
                                ),
                              ),
                            ],
                          ),
                          if (!comments.closed)
                            PositionedDirectional(
                              end: 0,
                              child: Opacity(
                                opacity: _hovered || _focused || _menuOpen
                                    ? 1
                                    : 0,
                                alwaysIncludeSemantics: true,
                                child: DecoratedBox(
                                  decoration: roundedBox(ws.surface),
                                  child: _actions(context),
                                ),
                              ),
                            ),
                        ],
                      ),
                    ),
                    if (widget.comment.quote case (
                      final view,
                      final mark,
                      final quote,
                    ))
                      InkWell(
                        onTap: () => comments.onQuote?.call(view, mark),
                        child: _passage(context, state, quote),
                      ),
                    if (comments.edited == id)
                      CommentBox(
                        key: ValueKey('edit $id'),
                        state: state,
                        draft: 'edit $id',
                        hint: 'Edit your comment…',
                        send: 'Save',
                        initial: text,
                        autofocus: true,
                        asks: false,
                        onCancel: () => comments.edit(null),
                        onSend: (changed) async {
                          final saved =
                              changed == text ||
                              await comments.change(id, changed);
                          if (saved) comments.edit(null);
                          return saved;
                        },
                      )
                    else
                      commentText(
                        context,
                        state,
                        text,
                        uiStyle(ws.text)
                            .copyWith(height: WsMetrics.lhUi / WsMetrics.fsUi),
                      ),
                    AskedAgents(
                      state: state,
                      comment: widget.comment,
                      title: text.split('\n').first,
                      answered: (agent) =>
                          comments.answeredBy(agent, widget.comment),
                    ),
                    if (_thread case final thread?)
                      Align(
                        alignment: .centerStart,
                        child: InkButton(
                          key: ValueKey('open thread $id'),
                          borderRadius: .circular(WsMetrics.radius),
                          onTap: () => askedLink.value = thread,
                          child: Padding(
                            padding: const .symmetric(
                              vertical: WsMetrics.space1,
                            ),
                            child: Text(
                              'Open thread',
                              style: uiStyle(ws.textMuted, WsMetrics.fwMedium),
                            ),
                          ),
                        ),
                      ),
                  ],
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }

  Widget _actions(BuildContext context) {
    final BridgeComment(:id, :answers, :resolved, :text) = widget.comment;
    final comments = widget.comments;
    return Row(
      mainAxisSize: .min,
      children: [
        LiquidIconButton(
          key: ValueKey('answer comment $id'),
          icon: LucideIcons.reply,
          tooltip: 'Answer',
          onPressed: () => comments.answer(answers ?? id),
        ),
        if (answers == null)
          LiquidIconButton(
            key: ValueKey('resolve comment $id'),
            icon: resolved ? LucideIcons.undo2 : LucideIcons.check,
            tooltip: resolved ? 'Reopen' : 'Resolve',
            onPressed: () => unawaited(comments.resolve(widget.comment)),
          ),
        MenuButton<VoidCallback>(
          key: ValueKey('comment menu $id'),
          tooltip: 'More',
          icon: LucideIcons.ellipsis,
          end: true,
          onOpen: () => setState(() => _menuOpen = true),
          onClose: () {
            if (mounted) setState(() => _menuOpen = false);
          },
          onSelected: (run) => run(),
          entries: (choose) => [
            if (_mine)
              MenuRow(
                key: const Key('edit comment'),
                icon: LucideIcons.pencil,
                label: 'Edit',
                onTap: () => choose(() => comments.edit(id)),
              ),
            MenuRow(
              key: const Key('copy comment'),
              icon: LucideIcons.copy,
              label: 'Copy text',
              onTap: () =>
                  choose(() => unawaited(SectionMarkdown.copyText(text))),
            ),
            const MenuDivider(),
            MenuRow(
              key: const Key('delete comment'),
              icon: LucideIcons.trash,
              label: 'Delete',
              danger: true,
              onTap: () => choose(() => unawaited(comments.delete(id))),
            ),
          ],
        ),
      ],
    );
  }
}

class const CommentBox({
  super.key,
  required final WorkspaceState state,
  required final String draft,
  required final String hint,
  required final String send,
  required final Future<bool> Function(String text) onSend,
  final String initial = '',
  final VoidCallback? onCancel,
  final FocusNode? focusNode,
  final bool autofocus = false,
  final bool asks = true,
  final bool Function(String)? canSend,
}) extends StatefulWidget {
  @override
  State<CommentBox> createState() => _CommentBoxState();
}

class _CommentBoxState() extends State<CommentBox> with Owns {
  late final _own = own(FocusNode(debugLabel: widget.hint));

  FocusNode get _focus => widget.focusNode ?? _own;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final agents = widget.asks ? widget.state.rowAgents : null;
    return CommentField(
      draft: (widget.state.commentDrafts, widget.draft),
      initial: widget.initial,
      hint: widget.hint,
      label: widget.canSend == null
          ? null
          : 'Comment to ${widget.initial.trim()}',
      send: widget.send,
      onSend: widget.onSend,
      lockedWhileSending: true,
      canSend: widget.canSend,
      keepOnCancel: widget.canSend != null,
      onCancel: widget.onCancel,
      focusNode: _focus,
      autofocus: widget.autofocus,
      maxLines: 12,
      style: uiStyle(ws.text).copyWith(height: WsMetrics.lhUi / WsMetrics.fsUi),
      decoration: .collapsed(hintText: null),
      layout: (text, field, send) => Column(
        crossAxisAlignment: .stretch,
        children: [
          ListenableBuilder(
            listenable: _focus,
            builder: (context, child) => Container(
              constraints: const BoxConstraints(minHeight: 40),
              padding: const EdgeInsetsDirectional.only(
                start: WsMetrics.space3,
                end: WsMetrics.space2,
              ),
              decoration: BoxDecoration(
                color: ws.surface,
                borderRadius: .circular(WsMetrics.radius),
                border: .all(
                  color: _focus.hasFocus ? ws.focus : ws.borderStrong,
                ),
              ),
              child: child,
            ),
            child: Row(
              crossAxisAlignment: .end,
              children: [
                Expanded(
                  child: Padding(
                    padding: const .symmetric(vertical: 9),
                    child: Actions(
                      actions: {
                        CopySelectionTextIntent: SectionMarkdown.plainCopy(
                          text,
                        ),
                      },
                      child: !widget.asks
                          ? field
                          : MentionField(
                              state: widget.state,
                              text: text,
                              group: widget.draft,
                              child: MergeSemantics(child: field),
                            ),
                    ),
                  ),
                ),
                const SizedBox(width: WsMetrics.space2),
                Padding(padding: const .symmetric(vertical: 6), child: send),
              ],
            ),
          ),
          if (agents != null) UnknownAgent(known: agents.known, text: text),
        ],
      ),
    );
  }
}
