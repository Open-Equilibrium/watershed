import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../after_build.dart';
import '../controls.dart';
import '../listening.dart';
import '../menu.dart';
import '../owned_subtree.dart';
import '../rust/api/workspace.dart';
import '../session/projects.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/chat_reference.dart';
import '../workspace/chooser.dart';
import '../workspace/media_block.dart';
import '../workspace/page_block.dart';
import '../workspace/page_views.dart';
import '../workspace/wheel_latch.dart';
import '../workspace/workspace_state.dart';
import 'action_area.dart';
import 'chat_blocks.dart';
import 'chat_view.dart';
import 'held_list.dart';

const defaultChatHeight = 480.0;
const minChatHeight = 360.0;
const maxChatHeight = 2000.0;
const _heightStep = 40.0;

class ChatBlock extends PageBlock {
  const ChatBlock({
    super.key,
    required super.views,
    required super.view,
    required this.chats,
  });

  final ChatBlocks chats;

  @override
  State<ChatBlock> createState() => _ChatBlockState();
}

class _ChatBlockState extends State<ChatBlock>
    with Listening
    implements CellDrop {
  late final ChatBlockSession _held;
  late final BlockWatch _watch;
  final _tile = FocusNode(debugLabel: 'Chat');
  final _composer = FocusNode(debugLabel: 'Chat composer');
  final _input = GlobalKey(debugLabel: 'Chat input');
  var _visible = false;
  var _scrolls = false;
  double? _dragged;

  PageViews get _views => widget.views;
  BridgeView get _view => widget.view;
  SessionState get _main => widget.chats.main;

  @override
  void initState() {
    super.initState();
    _held = widget.chats.of(_views.state, _views.page, _view.block);
    _watch = BlockWatch(_views, _view.block, _read, _views.state.readFailed);
    _views.blockRows[_view.id] = _rows;
    _views.cellDrops[_view.id] = this;
    listen(_views.focusBlock, _takeFocus);
    listen(_tile, _rebuild);
    afterBuild(() {
      listen(_held, _changed);
      _held.show(this, visible: _visible);
    });
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final visible = Visibility.of(context);
    if (visible == _visible) return;
    _visible = visible;
    afterBuild(() => _held.show(this, visible: _visible));
  }

  @override
  void dispose() {
    if (_views.blockRows[_view.id] == _rows) _views.blockRows.remove(_view.id);
    if (_views.cellDrops[_view.id] == this) _views.cellDrops.remove(_view.id);
    _watch.dispose();
    super.dispose();
    _held.leave(this);
    _tile.dispose();
    _composer.dispose();
  }

  void _changed() {
    if (!_live || _held.isNew) _scrolls = false;
    _rebuild();
    afterBuild(_takeFocus);
  }

  void _rebuild() {
    if (mounted) setState(() {});
  }

  Future<void> _read() async {
    try {
      await _held.read();
    } on Object catch (error) {
      if (mounted) _views.state.readFailed(error);
    }
  }

  void _takeFocus() {
    if (_views.focusBlock.value != _view.id) return;
    if (!_live) return;
    _views.focusBlock.value = null;
    _composer.requestFocus();
  }

  List<MenuEntry> _rows() => [
    MenuRow(
      key: const Key('choose chat'),
      icon: LucideIcons.messagesSquare,
      label: _held.isNew ? 'Choose a thread…' : 'Choose another thread…',
      onTap: () => unawaited(_choose()),
    ),
    MenuRow(
      icon: LucideIcons.trash,
      label: 'Delete',
      danger: true,
      onTap: _remove,
    ),
  ];

  void _remove() => unawaited(_views.removeBlock(_view));

  Future<void> _choose() async {
    final held = _held;
    String detailOf(HostThread listed) => [
      listed.thread.title,
      if (!_main.isNoProject(listed)) projectName(listed.root),
      if (_main.hostAddresses.length > 1) _hostName(listed.address),
    ].join(' · ');
    final picked = await chooseOne<HostThread>(
      context,
      dialogKey: const Key('chat chooser'),
      searchKey: const Key('chat search'),
      search: 'Search threads',
      none: 'No threads yet',
      items: [
        for (final listed in _main.recent.value)
          if (!listed.thread.archived) listed,
      ],
      withNew: !held.isNew,
      label: (listed) => listed == null ? 'New thread' : detailOf(listed),
      icon: (listed) => Icon(
        listed == null ? LucideIcons.plus : LucideIcons.messagesSquare,
        size: WsMetrics.iconSm,
        color: context.ws.textMuted,
      ),
      rowKey: (listed) => ValueKey('chat ${listed?.thread.id ?? 'new'}'),
    );
    switch (picked) {
      case (item: final listed?):
        await held.choose(listed);
      case (item: null):
        held.startNew();
      case null:
    }
  }

  String _hostName(String? address) =>
      _main.hostLabel?.call(address) ?? _main.hostNameOf(address);

  @override
  bool hover(Offset global) {
    final box = context.findRenderObject();
    return box is RenderBox &&
        box.hasSize &&
        (box.localToGlobal(Offset.zero) & box.size).contains(global);
  }

  @override
  void leave() {}

  @override
  Future<void> drop(List<MediaSource> sources, Offset global) async {}

  double get _height =>
      _dragged ?? _held.record?.height?.toDouble() ?? defaultChatHeight;

  void _resize(double height) {
    final next = height.clamp(minChatHeight, maxChatHeight).roundToDouble();
    if (next == _height && _dragged == null) return;
    setState(() => _dragged = next);
    unawaited(
      _views
          .write(
            mutation(
              BridgeMutationKind.setChatHeight,
              page: _views.page,
              block: _view.block,
              height: next.round(),
            ),
            [_view.block],
          )
          .then<void>((_) => _read(), onError: (Object _) {})
          .whenComplete(() {
            if (mounted && _dragged == next) setState(() => _dragged = null);
          }),
    );
  }

  bool get _live => _held.place == ChatPlace.shown && _held.session != null;

  bool _chains(Offset global) {
    if (!_scrolls) return true;
    final box = _input.currentContext?.findRenderObject();
    return box is RenderBox &&
        box.hasSize &&
        (box.localToGlobal(Offset.zero) & box.size).contains(global);
  }

  bool _measured(ScrollMetricsNotification changed) {
    if (changed.context.findAncestorWidgetOfExactType<HeldList>() != null) {
      _scrolls = changed.metrics.maxScrollExtent > 0;
    }
    return false;
  }

  Widget _chat() {
    final chats = widget.chats;
    final session = _held.session!;
    return WheelInside(
      chains: _chains,
      child: NotificationListener<ScrollMetricsNotification>(
        onNotification: _measured,
        child: OwnedSubtree(
          owner: session.current,
          builder: (_) => ChatView(
            state: session,
            input: KeyedSubtree(
              key: _input,
              child: ListenableBuilder(
                listenable: session.composerDrafts,
                builder: (context, _) => ActionArea(
                  state: session,
                  composer: session.composerDrafts.composer,
                  composerFocus: _composer,
                  chatSettings: chats.chatSettings,
                  keepsFocus: () => _tile.hasFocus,
                ),
              ),
            ),
            cards: chats.cards,
            chatSettings: chats.chatSettings,
            openCode: chats.openCode,
            onOpenDiff: (turn) => unawaited(_openDiff(turn)),
          ),
        ),
      ),
    );
  }

  Future<void> _openDiff(int turn) async {
    final onDiff = widget.chats.onDiff;
    await _held.openInMain();
    onDiff(turn);
  }

  Widget _state(String text, [List<Widget> actions = const []]) => Center(
    child: Padding(
      padding: const EdgeInsets.all(WsMetrics.space6),
      child: Column(
        mainAxisSize: MainAxisSize.min,
        spacing: WsMetrics.space3,
        children: [
          Text(
            text,
            textAlign: TextAlign.center,
            style: uiStyle(context.ws.textMuted),
          ),
          if (actions.isNotEmpty)
            Wrap(
              alignment: WrapAlignment.center,
              spacing: WsMetrics.space2,
              runSpacing: WsMetrics.space2,
              children: actions,
            ),
        ],
      ),
    ),
  );

  Widget get _another => SecondaryButton(
    label: 'Choose another thread…',
    onPressed: () => unawaited(_choose()),
  );

  Widget _body() {
    final host = switch (_held.chat?.address) {
      final address? => _hostName(address),
      null => 'another device',
    };
    return switch (_held.place) {
      ChatPlace.loading => const Center(child: LoadingRow()),
      ChatPlace.shown => _chat(),
      ChatPlace.failed => _state('Liquid could not open this thread.', [
        SecondaryButton(label: 'Try again', onPressed: _held.retry),
        _another,
      ]),
      ChatPlace.archived => _state('This thread is archived.', [
        SecondaryButton(
          label: 'Unarchive',
          onPressed: () =>
              unawaited(_main.archive(_held.listed!, archived: false)),
        ),
        _another,
      ]),
      ChatPlace.deleted => _state('This thread was deleted.', [
        _another,
        SecondaryButton(label: 'Delete Block', onPressed: _remove),
      ]),
      ChatPlace.offline => _state(
        'Liquid cannot reach the agent host of this chat. '
        '${_held.hostProblem ?? ''}',
        [
          SecondaryButton(
            label: 'Agent hosts',
            onPressed: widget.chats.onHosts,
          ),
        ],
      ),
      ChatPlace.unlinked => _state(
        'This chat runs on $host, which is not linked on this device.',
        [
          SecondaryButton(
            label: 'Agent hosts',
            onPressed: widget.chats.onHosts,
          ),
        ],
      ),
    };
  }

  String get _name => _held.isNew
      ? 'New thread'
      : _held.title.isEmpty
      ? 'Chat'
      : _held.title;

  String? get _detail => switch (_held.listed) {
    final listed? => [
      if (!_main.isNoProject(listed)) projectName(listed.root),
      _hostName(listed.address),
    ].join(' · '),
    null => null,
  };

  Widget _header() => ChatHeading(
    title: _name,
    detail: _detail,
    action: _held.isNew
        ? GhostButton(
            key: const Key('choose thread'),
            label: 'Choose a thread…',
            onPressed: () => unawaited(_choose()),
          )
        : _held.listed == null || _held.listed!.thread.archived
        ? null
        : LiquidIconButton(
            key: const Key('open chat'),
            icon: LucideIcons.maximize2,
            tooltip: 'Open in Messages',
            onPressed: () => unawaited(_held.openInMain()),
          ),
  );

  Widget _handle() {
    final ws = context.ws;
    return Semantics(
      container: true,
      slider: true,
      label: 'Chat height',
      value: '${_height.round()}',
      increasedValue:
          '${(_height + _heightStep).clamp(minChatHeight, maxChatHeight).round()}',
      decreasedValue:
          '${(_height - _heightStep).clamp(minChatHeight, maxChatHeight).round()}',
      onIncrease: () => _resize(_height + _heightStep),
      onDecrease: () => _resize(_height - _heightStep),
      child: MouseRegion(
        cursor: SystemMouseCursors.resizeUpDown,
        child: GestureDetector(
          key: const Key('chat height'),
          behavior: HitTestBehavior.opaque,
          excludeFromSemantics: true,
          onVerticalDragUpdate: (details) => setState(
            () => _dragged = (_height + details.delta.dy).clamp(
              minChatHeight,
              maxChatHeight,
            ),
          ),
          onVerticalDragEnd: (_) => _resize(_height),
          onVerticalDragCancel: () => setState(() => _dragged = null),
          child: SizedBox(
            height: WsMetrics.space3,
            child: Center(
              child: Container(
                width: 32,
                height: 3,
                decoration: roundedBox(ws.borderStrong),
              ),
            ),
          ),
        ),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final inside = _tile.hasFocus && !_tile.hasPrimaryFocus;
    return Semantics(
      container: true,
      explicitChildNodes: true,
      label: 'Chat, $_name',
      hint: _live ? 'Press Enter to write, Escape to leave' : null,
      child: CallbackShortcuts(
        bindings: {
          if (_tile.hasPrimaryFocus) ...{
            if (_live)
              const SingleActivator(LogicalKeyboardKey.enter):
                  _composer.requestFocus,
            const SingleActivator(LogicalKeyboardKey.arrowUp, alt: true): () =>
                _resize(_height - _heightStep),
            const SingleActivator(
              LogicalKeyboardKey.arrowDown,
              alt: true,
            ): () =>
                _resize(_height + _heightStep),
          } else
            const SingleActivator(LogicalKeyboardKey.escape):
                _tile.requestFocus,
        },
        child: Focus(
          focusNode: _tile,
          descendantsAreTraversable: inside || !_live,
          child: Listener(
            onPointerDown: (_) {
              if (!_tile.hasFocus) _tile.requestFocus();
            },
            child: Container(
              key: Key('chat ${_view.id}'),
              height: _height,
              margin: const EdgeInsets.symmetric(vertical: WsMetrics.space1),
              decoration: roundedBox(ws.card, border: ws.border),
              foregroundDecoration: _tile.hasPrimaryFocus
                  ? roundedBox(null, border: ws.accent, width: 2)
                  : null,
              clipBehavior: Clip.antiAlias,
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  _header(),
                  Expanded(child: _body()),
                  _handle(),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }
}
