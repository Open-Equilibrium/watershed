import 'package:flutter/material.dart';

import '../controls.dart';
import '../format.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../told.dart';
import 'sync.dart';

enum HostPartKind() {
  failed,
  differs,
  waiting,
}

typedef HostPartLabel = ({HostPartKind kind, String text});

HostPartLabel? hostLabel(HostResult result) {
  String who(List<HostState> states) =>
      states.length == 1 ? states.single.name : '${states.length} hosts';
  if (result.failed.isNotEmpty) {
    return (kind: .failed, text: 'Failed on ${who(result.failed)}');
  }
  if (result.differs.isNotEmpty) {
    return (kind: .differs, text: 'Changed on ${who(result.differs)}');
  }
  final waiting = result.waiting;
  if (waiting.isEmpty) return null;
  return (
    kind: .waiting,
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

class const HostPart({
  super.key,
  required final CapabilitiesSync sync,
  required final String itemId,
  final VoidCallback? review,
  final VoidCallback? openAgentHosts,
}) extends StatefulWidget {
  @override
  State<HostPart> createState() => _HostPartState();
}

class _HostPartState() extends State<HostPart> {
  final _tip = GlobalKey<TooltipState>();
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
    }
    setState(() {});
  }

  @override
  Widget build(BuildContext context) {
    final block = widget.sync.blockOfItem(widget.itemId);
    final result = _result();
    final label = _shown;
    final news = _started ? _announcement : null;
    final live = Told(
      news ?? '',
      child: Semantics(label: news, child: const SizedBox.shrink()),
    );
    if (block == null || result == null || label == null) return live;
    final ws = context.ws;
    final color = switch (label.kind) {
      .failed => ws.danger,
      .differs => ws.warning,
      .waiting => ws.textMuted,
    };
    final icon = switch (label.kind) {
      .failed => LucideIcons.circleX,
      .differs => LucideIcons.arrowLeftRight,
      .waiting => LucideIcons.clock,
    };
    Widget face(BuildContext _, bool hovered, bool focused) => FocusRing(
      shown: focused,
      shape: const StadiumBorder(),
      child: Container(
        height: 24,
        padding: const .symmetric(horizontal: WsMetrics.space2),
        decoration: ShapeDecoration(
          shape: const StadiumBorder(),
          color: hovered ? ws.hoverCard : null,
        ),
        child: Row(
          mainAxisSize: .min,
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
    if (label.kind == .waiting) {
      part = _Waiting(
        tipKey: _tip,
        tip: waitingTip(result.waiting),
        spoken: '${label.text}. ${_waitingSpoken(result.waiting)}',
        face: face,
      );
    } else {
      part = ChromeButton(
        label: label.text,
        onPressed:
            (label.kind == .failed ? widget.openAgentHosts : widget.review) ??
            () {},
        builder: face,
      );
    }
    return Row(
      mainAxisSize: .min,
      children: [
        ExcludeSemantics(
          child: Padding(
            padding: const .symmetric(horizontal: WsMetrics.space1),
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
}

class const _Waiting({
  required final GlobalKey<TooltipState> tipKey,
  required final String tip,
  required final String spoken,
  required final Widget Function(
    BuildContext context,
    bool hovered,
    bool focused,
  )
  face,
}) extends StatelessWidget {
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

class const _FocusShows({
  required final VoidCallback onFocus,
  required final Widget Function(
    BuildContext context,
    bool hovered,
    bool focused,
  )
  builder,
}) extends StatefulWidget {
  @override
  State<_FocusShows> createState() => _FocusShowsState();
}

class _FocusShowsState() extends State<_FocusShows> {
  var _focused = false;
  var _hovered = false;

  @override
  Widget build(BuildContext context) => FocusableActionDetector(
    onShowFocusHighlight: (focused) => setState(() => _focused = focused),
    onShowHoverHighlight: (hovered) => setState(() => _hovered = hovered),
    onFocusChange: (focused) {
      if (focused) widget.onFocus();
    },
    child: widget.builder(context, _hovered, _focused),
  );
}
