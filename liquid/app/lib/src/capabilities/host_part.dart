import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../agent_hosts/agent_hosts.dart';
import '../controls.dart';
import '../format.dart';
import '../menu.dart';
import '../shortcuts/keymap.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'differs.dart';
import 'sync.dart';

enum HostPartKind { failed, differs, waiting }

typedef HostPartLabel = ({HostPartKind kind, String text});

HostPartLabel? hostLabel(HostResult result) {
  String who(List<HostState> states) =>
      states.length == 1 ? states.single.name : '${states.length} hosts';
  if (result.failed.isNotEmpty) {
    return (kind: HostPartKind.failed, text: 'Failed on ${who(result.failed)}');
  }
  if (result.differs.isNotEmpty) {
    return (
      kind: HostPartKind.differs,
      text: 'Differs on ${who(result.differs)}',
    );
  }
  final waiting = result.waiting;
  if (waiting.isEmpty) return null;
  return (
    kind: HostPartKind.waiting,
    text: waiting.length == result.following && waiting.length > 1
        ? 'Waiting for all agent hosts'
        : 'Waiting for ${who(waiting)}',
  );
}

({String head, String tail}) _why(HostState host) {
  final state = host.state as Waiting;
  if (state.asks) {
    return (
      head: '${host.name} has capability sets this Workspace does not have',
      tail:
          'it gets this Workspace once you add them or apply without them in '
          'Settings › Agent hosts.',
    );
  }
  final since = switch (state.since) {
    final at? => ' since ${formatClock(at)}',
    null => '',
  };
  return state.offline
      ? (
          head: '${host.name} is offline$since',
          tail: 'it gets this change when it is back.',
        )
      : (
          head: '${host.name} has not answered$since',
          tail: 'it gets this change when it answers.',
        );
}

String waitingTip(List<HostState> waiting) => [
  for (final host in waiting)
    if (_why(host) case (:final head, :final tail))
      '$head. ${tail[0].toUpperCase()}${tail.substring(1)}',
].join(' ');

String _waitingSpoken(List<HostState> waiting) => [
  for (final host in waiting)
    if (_why(host) case (:final head, :final tail)) '$head; $tail',
].join(' ');

class HostPart extends StatefulWidget {
  const HostPart({
    super.key,
    required this.sync,
    required this.itemId,
    this.openAgentHosts,
  });

  final CapabilitiesSync sync;
  final String itemId;
  final VoidCallback? openAgentHosts;

  @override
  State<HostPart> createState() => _HostPartState();
}

class _HostPartState extends State<HostPart> {
  final _popup = OverlayPortalController();
  final _first = FocusNode(debugLabel: 'Host part popup');
  final _tip = GlobalKey<TooltipState>();
  FocusNode? _returnTo;
  HostPartLabel? _shown;
  String? _announcement;
  var _started = false;

  @override
  void initState() {
    super.initState();
    widget.sync.addListener(_changed);
    _shown = _label();
  }

  @override
  void didUpdateWidget(HostPart old) {
    super.didUpdateWidget(old);
    if (old.sync != widget.sync) {
      old.sync.removeListener(_changed);
      widget.sync.addListener(_changed);
    }
  }

  @override
  void dispose() {
    widget.sync.removeListener(_changed);
    _first.dispose();
    super.dispose();
  }

  HostResult? _result() => switch (widget.sync.blockOfItem(widget.itemId)) {
    final block? => widget.sync.resultOf(block),
    null => null,
  };

  HostPartLabel? _label() => switch (_result()) {
    final result? => hostLabel(result),
    null => null,
  };

  void _changed() {
    if (!mounted) return;
    final next = _label();
    if (next != _shown) {
      final item = widget.sync.displayName(widget.itemId);
      _announcement = switch (next) {
        (:final text, kind: _) =>
          '$item: ${text[0].toLowerCase()}${text.substring(1)}',
        null => '$item: on all agent hosts',
      };
      _started = true;
      _shown = next;
      if (next == null || next.kind == HostPartKind.waiting) _close();
    }
    setState(() {});
  }

  void _open() {
    _returnTo = FocusManager.instance.primaryFocus;
    setState(_popup.show);
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted && _first.context != null) _first.requestFocus();
    });
  }

  void _close() {
    if (!_popup.isShowing) return;
    _popup.hide();
    final back = _returnTo;
    if (back != null && back.context != null) back.requestFocus();
    if (mounted) setState(() {});
  }

  Future<void> _act(Future<void> Function() action, String failure) async {
    try {
      await action();
    } on Object catch (error) {
      widget.sync.notice?.call('$failure ${messageOf(error)}');
    }
  }

  void _takeOver(HostState host, CapabilityBlock block) {
    _close();
    final item = widget.sync.nameOfBlock(block);
    unawaited(
      _act(
        () => widget.sync.takeOver(host.address, block),
        'Could not take over $item from ${host.name}.',
      ),
    );
  }

  Future<void> _overwrite(HostState host, CapabilityBlock block) async {
    final back = _returnTo;
    _close();
    final item = widget.sync.nameOfBlock(block);
    final ours = widget.sync.desired[block];
    final overwrite = widget.sync.overwriter(host.address, block);
    final confirmed = ours == null
        ? await confirmRemove(
            context,
            item: item,
            host: host.name,
            returnTo: back,
          )
        : await confirmOverwrite(
            context,
            item: item,
            host: host.name,
            lines: compactDiff(
              hostVersion((host.state as Differs).report),
              ours,
            ),
            returnTo: back,
          );
    if (!confirmed) return;
    await _act(overwrite, 'Could not overwrite $item on ${host.name}.');
  }

  @override
  Widget build(BuildContext context) {
    final block = widget.sync.blockOfItem(widget.itemId);
    final result = _result();
    final label = _shown;
    final live = Semantics(
      liveRegion: true,
      label: _started ? _announcement : null,
      child: const SizedBox.shrink(),
    );
    if (block == null || result == null || label == null) return live;
    final ws = context.ws;
    final color = switch (label.kind) {
      HostPartKind.failed => ws.danger,
      HostPartKind.differs => ws.warning,
      HostPartKind.waiting => ws.textMuted,
    };
    final icon = switch (label.kind) {
      HostPartKind.failed => LucideIcons.circleX,
      HostPartKind.differs => LucideIcons.arrowLeftRight,
      HostPartKind.waiting => LucideIcons.clock,
    };
    Widget face(bool hovered, bool focused) => FocusRing(
      shown: focused,
      shape: const StadiumBorder(),
      child: Container(
        height: 24,
        padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space2),
        decoration: ShapeDecoration(
          shape: const StadiumBorder(),
          color: hovered || _popup.isShowing ? ws.hoverCard : null,
        ),
        child: Row(
          mainAxisSize: MainAxisSize.min,
          spacing: WsMetrics.space1,
          children: [
            Icon(icon, size: WsMetrics.iconMd, color: color),
            Text(
              label.text,
              style: TextStyle(
                color: color,
                fontSize: WsMetrics.fsSmall,
                fontWeight: WsMetrics.fwSemibold,
              ),
            ),
          ],
        ),
      ),
    );
    final Widget part;
    if (label.kind == HostPartKind.waiting) {
      part = _Waiting(
        tipKey: _tip,
        tip: waitingTip(result.waiting),
        spoken: '${label.text}. ${_waitingSpoken(result.waiting)}',
        face: face,
      );
    } else {
      part = AnchoredMenu(
        controller: _popup,
        width: 520,
        onTapOutside: (_) => _close(),
        menu: (context) => CallbackShortcuts(
          bindings: {const Keys(LogicalKeyboardKey.escape).activator: _close},
          child: FocusScope(
            child: Semantics(
              scopesRoute: true,
              namesRoute: true,
              explicitChildNodes: true,
              label:
                  '${widget.sync.displayName(widget.itemId)} ${label.text[0].toLowerCase()}${label.text.substring(1)}',
              child: FloatingPanel(
                width: 520,
                padding: const EdgeInsets.fromLTRB(
                  WsMetrics.space4,
                  WsMetrics.space3,
                  WsMetrics.space3,
                  WsMetrics.space3,
                ),
                child: _popupBody(result, block),
              ),
            ),
          ),
        ),
        child: ChromeButton(
          label: label.text,
          expanded: _popup.isShowing,
          onPressed: () => _popup.isShowing ? _close() : _open(),
          builder: (context, hovered, focused) => face(hovered, focused),
        ),
      );
    }
    return Row(
      mainAxisSize: MainAxisSize.min,
      children: [
        ExcludeSemantics(
          child: Padding(
            padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space1),
            child: Text(
              '·',
              style: TextStyle(
                color: ws.textFaint,
                fontSize: WsMetrics.fsSmall,
              ),
            ),
          ),
        ),
        part,
        live,
      ],
    );
  }

  Widget _popupBody(HostResult result, CapabilityBlock block) {
    final sync = widget.sync;
    final item = sync.nameOfBlock(block);
    if (result.failed.isNotEmpty) {
      final failing = {for (final host in result.states) host.address};
      return FailedPopup(
        item: item,
        failed: result.failed,
        having: [
          for (final address in sync.followers)
            if (!failing.contains(address)) sync.nameOf(address),
        ],
        first: _first,
        onRetry: (host) {
          _close();
          unawaited(sync.retry(host.address));
        },
        onAgentHosts: switch (widget.openAgentHosts) {
          final open? => () {
            _close();
            open();
          },
          null => null,
        },
      );
    }
    final differing = {for (final host in result.differs) host.address};
    return DiffersPopup(
      item: item,
      ours: sync.desired[block],
      differs: result.differs,
      others: [
        for (final address in sync.followers)
          if (!differing.contains(address)) sync.nameOf(address),
      ],
      first: _first,
      onTakeOver: (host) => _takeOver(host, block),
      onOverwrite: (host) => unawaited(_overwrite(host, block)),
    );
  }
}

class _Waiting extends StatelessWidget {
  const _Waiting({
    required this.tipKey,
    required this.tip,
    required this.spoken,
    required this.face,
  });

  final GlobalKey<TooltipState> tipKey;
  final String tip;
  final String spoken;
  final Widget Function(bool hovered, bool focused) face;

  @override
  Widget build(BuildContext context) => Tooltip(
    key: tipKey,
    message: tip,
    excludeFromSemantics: true,
    child: Semantics(
      label: spoken,
      child: ExcludeSemantics(
        child: _FocusShows(
          onFocus: () => tipKey.currentState?.ensureTooltipVisible(),
          builder: face,
        ),
      ),
    ),
  );
}

class _FocusShows extends StatefulWidget {
  const _FocusShows({required this.onFocus, required this.builder});

  final VoidCallback onFocus;
  final Widget Function(bool hovered, bool focused) builder;

  @override
  State<_FocusShows> createState() => _FocusShowsState();
}

class _FocusShowsState extends State<_FocusShows> {
  var _focused = false;
  var _hovered = false;

  @override
  Widget build(BuildContext context) => FocusableActionDetector(
    onShowFocusHighlight: (focused) => setState(() => _focused = focused),
    onShowHoverHighlight: (hovered) => setState(() => _hovered = hovered),
    onFocusChange: (focused) {
      if (focused) widget.onFocus();
    },
    child: widget.builder(_hovered, _focused),
  );
}
