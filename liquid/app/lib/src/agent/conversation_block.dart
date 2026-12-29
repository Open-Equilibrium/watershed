import 'dart:async';

import 'package:flutter/material.dart';

import '../after_build.dart';
import '../browser/browser_address.dart' show browserIsLoopback;
import '../controls.dart';
import '../height_handle.dart';
import '../listening.dart';
import '../menu.dart';
import '../rust/api/workspace.dart';
import '../session/projects.dart';
import '../session/session_state.dart';
import '../shortcuts/keymap.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/chooser.dart';
import '../workspace/conversation_reference.dart';
import '../workspace/media_block.dart';
import '../workspace/page_block.dart';
import '../workspace/page_views.dart';
import '../workspace/section/section_links.dart' show Links, linkModifierHeld;
import '../workspace/wheel_latch.dart';
import '../workspace/workspace_state.dart';
import 'beside_chat.dart';
import 'conversation_blocks.dart';
import 'held_list.dart';

const defaultConversationHeight = 480.0;
const minConversationHeight = 360.0;
const maxConversationHeight = 2000.0;
const _heightStep = 40.0;

class const ConversationBlock({
  super.key,
  required super.views,
  required super.view,
  required final ConversationBlocks conversations,
}) extends PageBlock {
  @override
  State<ConversationBlock> createState() => _ConversationBlockState();
}

class _ConversationBlockState()
    extends State<ConversationBlock>
    with Listening
    implements CellDrop {
  late final ConversationBlockSession _held;
  late final BlockWatch _watch;
  final _tile = FocusNode(debugLabel: 'Conversation');
  final _composer = FocusNode(debugLabel: 'Conversation composer');
  final _finding = ValueNotifier(false);
  final _input = GlobalKey(debugLabel: 'Conversation input');
  var _visible = false;
  var _scrolls = false;
  double? _dragged;

  PageViews get _views => widget.views;
  BridgeView get _view => widget.view;
  SessionState get _main => widget.conversations.main;

  @override
  void initState() {
    super.initState();
    _held = widget.conversations.of(_views.state, _views.page, _view.block);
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
    _finding.dispose();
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
      key: const Key('choose conversation'),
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
      dialogKey: const Key('conversation chooser'),
      searchKey: const Key('conversation search'),
      search: 'Search threads',
      none: 'No threads yet',
      items: [
        for (final listed in _main.recent.value)
          if (!listed.thread.archived) listed,
      ],
      withNew: !held.isNew,
      label: (listed) => listed == null ? 'New thread' : detailOf(listed),
      icon: (listed) => SmallIcon(
        listed == null ? LucideIcons.plus : LucideIcons.messagesSquare,
        context.ws.textMuted,
      ),
      rowKey: (listed) =>
          ValueKey('conversation ${listed?.thread.id ?? 'new'}'),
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
        (box.localToGlobal(.zero) & box.size).contains(global);
  }

  @override
  void leave() {}

  @override
  Future<void> drop(List<MediaSource> sources, Offset global) async {}

  double get _height =>
      _dragged ?? _held.record?.height?.toDouble() ?? defaultConversationHeight;

  void _resize(double height) {
    final next = height
        .clamp(minConversationHeight, maxConversationHeight)
        .roundToDouble();
    if (next == _height && _dragged == null) return;
    setState(() => _dragged = next);
    unawaited(
      _views
          .write(
            mutation(
              .setConversationHeight,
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

  bool get _live => _held.place == .shown && _held.session != null;

  bool _chains(Offset global) {
    if (!_scrolls) return true;
    final box = _input.currentContext?.findRenderObject();
    return box is RenderBox &&
        box.hasSize &&
        (box.localToGlobal(.zero) & box.size).contains(global);
  }

  bool _measured(ScrollMetricsNotification changed) {
    final context = changed.context;
    final list = context.findAncestorWidgetOfExactType<HeldList>();
    final scrolled = context.findAncestorWidgetOfExactType<Scrollable>();
    if (list != null && scrolled?.controller == list.controller) {
      _scrolls = changed.metrics.maxScrollExtent > 0;
    }
    return false;
  }

  Widget _conversation() {
    final conversations = widget.conversations;
    final session = _held.session!;
    return WheelInside(
      chains: _chains,
      child: NotificationListener<ScrollMetricsNotification>(
        onNotification: _measured,
        child: BesideChat(
          session: session,
          inputKey: _input,
          composerFocus: _composer,
          finding: _finding,
          shown: () => _tile.hasFocus,
          diffSettings: conversations.diffSettings,
          onOpenDiff: (turn) => unawaited(_openDiff(turn)),
          onRun: (command) => unawaited(_run(command)),
          onOpenTerminal: (id) => unawaited(_openTerminal(id)),
          cards: conversations.cards,
          chatSettings: conversations.chatSettings,
          openCode: conversations.openCode,
          tookLink: _tookLink,
        ),
      ),
    );
  }

  Future<void> _run(String command) async {
    final onRun = widget.conversations.onRun;
    if (await _held.openInMain()) onRun(command);
  }

  bool _tookLink(String url) {
    final address = Uri.tryParse(url);
    if (address == null || !browserIsLoopback(address)) return false;
    unawaited(_openLocal(url));
    return true;
  }

  Future<void> _openLocal(String url) async {
    if (linkModifierHeld && _held.session?.thread.address == null) {
      return Links.browse(url);
    }
    if (await _held.openInMain()) await Links.open(url);
  }

  Future<void> _openTerminal(String id) async {
    final onTerminal = widget.conversations.onTerminal;
    if (await _held.openInMain()) onTerminal(id);
  }

  Future<void> _openDiff(int turn) async {
    final onDiff = widget.conversations.onDiff;
    await _held.openInMain();
    onDiff(turn);
  }

  Widget _state(String text, [List<Widget> actions = const []]) => Center(
    child: Padding(
      padding: const .all(WsMetrics.space6),
      child: Column(
        mainAxisSize: .min,
        spacing: WsMetrics.space3,
        children: [
          Text(text, textAlign: .center, style: uiStyle(context.ws.textMuted)),
          if (actions.isNotEmpty)
            Wrap(
              alignment: .center,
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
    final host = switch (_held.conversation?.address) {
      final address? => _hostName(address),
      null => 'another device',
    };
    return switch (_held.place) {
      .loading => const Center(child: LoadingRow()),
      .shown => _conversation(),
      .failed => _state('Liquid could not open this thread.', [
        SecondaryButton(label: 'Try again', onPressed: _held.retry),
        _another,
      ]),
      .archived => _state('This thread is archived.', [
        SecondaryButton(
          label: 'Unarchive',
          onPressed: () =>
              unawaited(_main.archive(_held.listed!, archived: false)),
        ),
        _another,
      ]),
      .deleted => _state('This thread was deleted.', [
        _another,
        SecondaryButton(label: 'Delete Block', onPressed: _remove),
      ]),
      .offline => _state(
        'Liquid cannot reach the agent host of this conversation. '
        '${_held.hostProblem ?? ''}',
        [
          SecondaryButton(
            label: 'Agent hosts',
            onPressed: widget.conversations.onHosts,
          ),
        ],
      ),
      .unlinked => _state(
        'This conversation runs on $host, which is not linked on this device.',
        [
          SecondaryButton(
            label: 'Agent hosts',
            onPressed: widget.conversations.onHosts,
          ),
        ],
      ),
    };
  }

  String get _name => _held.isNew
      ? 'New thread'
      : _held.title.isEmpty
      ? 'Conversation'
      : _held.title;

  String? get _detail => switch (_held.listed) {
    final listed? => [
      if (!_main.isNoProject(listed)) projectName(listed.root),
      _hostName(listed.address),
    ].join(' · '),
    null => null,
  };

  Widget _header() => ConversationHeading(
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
            key: const Key('open conversation'),
            icon: LucideIcons.maximize2,
            tooltip: 'Open in Messages',
            onPressed: () => unawaited(_held.openInMain()),
          ),
  );

  Widget _handle() => HeightHandle(
    key: const Key('conversation height'),
    label: 'Conversation height',
    height: _height,
    min: minConversationHeight,
    max: maxConversationHeight,
    step: _heightStep,
    onDrag: (height) => setState(() => _dragged = height),
    onResize: _resize,
  );

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final inside = _tile.hasFocus && !_tile.hasPrimaryFocus;
    return Semantics(
      container: true,
      explicitChildNodes: true,
      label: 'Conversation, $_name',
      hint: _live ? 'Press Enter to write, Escape to leave' : null,
      child: CallbackShortcuts(
        bindings: {
          if (_live)
            ...Keymap.of(context)
                .bind({.findInThread: () => _finding.value = true}),
          if (_tile.hasPrimaryFocus) ...{
            if (_live) const SingleActivator(.enter): _composer.requestFocus,
            const SingleActivator(.arrowUp, alt: true): () =>
                _resize(_height - _heightStep),
            const SingleActivator(.arrowDown, alt: true): () =>
                _resize(_height + _heightStep),
          } else
            const SingleActivator(.escape): _tile.requestFocus,
        },
        child: Focus(
          focusNode: _tile,
          descendantsAreTraversable: inside || !_live,
          child: Listener(
            onPointerDown: (_) {
              if (!_tile.hasFocus) _tile.requestFocus();
            },
            child: Container(
              key: Key('conversation ${_view.id}'),
              height: _height,
              margin: const .symmetric(vertical: WsMetrics.space1),
              decoration: roundedBox(ws.card, border: ws.border),
              foregroundDecoration: _tile.hasPrimaryFocus
                  ? roundedBox(null, border: ws.accent, width: 2)
                  : null,
              clipBehavior: .antiAlias,
              child: Column(
                crossAxisAlignment: .stretch,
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
