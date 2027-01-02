import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../owns.dart';
import '../after_build.dart';
import '../controls.dart';
import '../format.dart';
import '../session/session_state.dart';
import '../shortcuts/keymap.dart';
import '../shortcuts/shortcut_reveal.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../told.dart';
import 'thread_card.dart';
import 'thread_undo_keys.dart';

const noticeFade = Duration(seconds: 6);

class const StatusBar({
  super.key,
  required final SessionState state,
  required final String keys,
  final ValueListenable<RunStatus>? conversations,
  final ValueListenable<String?>? cells,
  final ValueListenable<Working?>? working,
}) extends StatefulWidget {
  @override
  State<StatusBar> createState() => _StatusBarState();
}

class _StatusBarState() extends State<StatusBar> with Owns {
  final _list = OverlayPortalController();
  final _anchor = LayerLink();
  late final _listFocus = own(FocusNode(debugLabel: 'notifications'));
  Timer? _fade;

  bool _canUndo = false;

  void _focusChanged() {
    final canUndo =
        FocusScope.of(context, createDependency: false).hasFocus &&
        !ThreadUndoKeys.typing;
    if (_canUndo != canUndo) setState(() => _canUndo = canUndo);
  }

  bool _offersKey(Notice? notice) =>
      notice?.undo != null &&
      identical(notice, widget.state.workspaceRestore.value) &&
      widget.working?.value == null &&
      (ModalRoute.of(context)?.isCurrent ?? true) &&
      _canUndo;

  void _undo(Notice notice) {
    if (notice.until == null) widget.state.withdraw(notice);
    notice.undo!();
  }

  KeyEventResult _key(KeyEvent event) {
    final notice = widget.state.notice.value;
    if (event is! KeyDownEvent ||
        !withLead(.keyZ).accepts(event, HardwareKeyboard.instance) ||
        !_offersKey(notice)) {
      return .ignored;
    }
    _undo(notice!);
    return .handled;
  }

  void _toggle() {
    if (_list.isShowing) return _list.hide();
    _list.show();
    widget.state.noticeRead();
    if (widget.state.notice.value?.until != null) _fadeLater(read: true);
    afterBuild(() {
      if (_list.isShowing) _listFocus.requestFocus();
    });
  }

  @override
  void initState() {
    super.initState();
    listen(FocusManager.instance, _focusChanged);
    afterBuild(_focusChanged);
    FocusManager.instance.addEarlyKeyEventHandler(_key);
    _known = widget.state.notices.value;
    listen(widget.state.thread.request, _asked);
    listen(widget.state.notice, _noticed);
    _noticed();
    listen(widget.state.notices, _tell);
  }

  @override
  void dispose() {
    FocusManager.instance.removeEarlyKeyEventHandler(_key);
    _fade?.cancel();
    super.dispose();
  }

  late List<Notice> _known;

  void _tell() {
    final before = _known;
    _known = widget.state.notices.value;
    if (_known.lastOrNull case final notice? when !before.contains(notice)) {
      announce(context, notice.text);
    }
  }

  void _noticed() {
    _fade?.cancel();
    final notice = widget.state.notice.value;
    if (notice == null || notice.level == .error) {
      return;
    }
    _fadeLater();
  }

  void _fadeLater({bool read = false}) {
    _fade?.cancel();
    _fade = Timer(noticeFade, () => widget.state.dismissNotice(faded: !read));
  }

  void _asked() {
    if (widget.state.thread.request.value != null) _list.hide();
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final state = widget.state;
    final text = TextStyle(
      color: ws.textMuted,
      fontSize: WsMetrics.fsSmall,
      fontFeatures: const [.tabularFigures()],
    );
    return Container(
      height: 30,
      padding: const .symmetric(horizontal: WsMetrics.space5),
      child: ListenableBuilder(
        listenable: .merge([
          state.thread.status,
          state.thread.totals,
          state.notice,
          state.workspaceRestore,
          state.notices,
          ?widget.conversations,
          ?widget.cells,
          ?widget.working,
        ]),
        builder: (context, _) {
          final (label, color) = statusLabel(
            context,
            state.thread.status.value == RunStatus.idle
                ? widget.conversations?.value ?? RunStatus.idle
                : state.thread.status.value,
          );
          final totals = state.thread.totals.value;
          final working = widget.working?.value;
          final notice = working == null ? state.notice.value : null;
          final cells = working?.text ?? widget.cells?.value;
          final more = state.notices.value.length - 1;
          return Row(
            children: [
              Expanded(
                child: Row(
                  children: [
                    Flexible(
                      child: CompositedTransformTarget(
                        link: _anchor,
                        child: OverlayPortal(
                          controller: _list,
                          overlayChildBuilder: (context) => TapRegion(
                            groupId: _list,
                            onTapOutside: (_) => _list.hide(),
                            child: _NoticeList(
                              state: state,
                              link: _anchor,
                              focus: _listFocus,
                              onClose: _list.hide,
                            ),
                          ),
                          child: TapRegion(
                            groupId: _list,
                            child: Semantics(
                              container: true,
                              child: InkButton(
                                onTap: _toggle,
                                child: Row(
                                  mainAxisSize: .min,
                                  children: [
                                    if (notice != null) ...[
                                      Icon(
                                        _mark(notice.level),
                                        size: 13,
                                        color: _tone(context, notice.level),
                                      ),
                                      const SizedBox(width: WsMetrics.space2),
                                    ],
                                    Flexible(
                                      child: Text(
                                        notice?.text ?? cells ?? '● $label',
                                        key: const Key('status'),
                                        maxLines: 1,
                                        overflow: .ellipsis,
                                        style: text.copyWith(
                                          color: notice == null
                                              ? (cells == null
                                                    ? color
                                                    : ws.textMuted)
                                              : _tone(context, notice.level),
                                        ),
                                      ),
                                    ),
                                    if (notice != null && more > 0) ...[
                                      const SizedBox(width: WsMetrics.space2),
                                      Text(
                                        '· $more more',
                                        style: text.copyWith(
                                          color: ws.textFaint,
                                        ),
                                      ),
                                    ],
                                  ],
                                ),
                              ),
                            ),
                          ),
                        ),
                      ),
                    ),
                    for (final (key, label, onTap) in [
                      ('status cancel', 'Cancel', working?.cancel),
                      (
                        'status undo',
                        _offersKey(notice) ? 'Undo ${shownKeys('⌘Z')}' : 'Undo',
                        notice?.undo == null ? null : () => _undo(notice!),
                      ),
                      (
                        'status open',
                        notice?.openLabel ?? 'Open',
                        notice?.open,
                      ),
                    ])
                      if (onTap != null) ...[
                        const SizedBox(width: WsMetrics.space3),
                        KeyedSubtree(
                          key: ValueKey((key, notice)),
                          child: InkButton(
                            key: Key(key),
                            onTap: onTap,
                            child: Text(
                              label,
                              style: text.copyWith(color: ws.accent),
                            ),
                          ),
                        ),
                      ],
                    const SizedBox(width: WsMetrics.space6),
                    Text(
                      '${formatTokens(totals.input)} in · ${formatTokens(totals.output)} out',
                      style: text,
                    ),
                  ],
                ),
              ),
              if (ShortcutReveal.shown(context))
                Text(widget.keys, style: text.copyWith(color: ws.textFaint)),
            ],
          );
        },
      ),
    );
  }
}

IconData _mark(NoticeLevel level) => switch (level) {
  .info => LucideIcons.info,
  .warning || .error => LucideIcons.triangleAlert,
};

Color _tone(BuildContext context, NoticeLevel level) => switch (level) {
  .info => context.ws.textMuted,
  .warning => context.ws.warning,
  .error => context.ws.danger,
};

class const _NoticeList({
  required final SessionState state,
  required final LayerLink link,
  required final FocusNode focus,
  required final VoidCallback onClose,
}) extends StatefulWidget {
  @override
  State<_NoticeList> createState() => _NoticeListState();
}

class _NoticeListState() extends State<_NoticeList> {
  late Notice? _open = switch (widget.state.notice.value) {
    final shown? when shown.until != null => shown,
    _ => null,
  };

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final state = widget.state;
    final small = smallStyle(ws.textFaint);
    return CallbackShortcuts(
      bindings: {escapeKey: widget.onClose},
      child: Focus(
        focusNode: widget.focus,
        child: CompositedTransformFollower(
          link: widget.link,
          targetAnchor: .topLeft,
          followerAnchor: .bottomLeft,
          offset: const Offset(-WsMetrics.space2, -WsMetrics.space3),
          child: Align(
            alignment: .bottomLeft,
            child: FloatingPanel(
              width: 320,
              constraints: const BoxConstraints(maxHeight: 320),
              padding: const .all(WsMetrics.space2),
              child: Material(
                type: .transparency,
                child: ValueListenableBuilder(
                  valueListenable: state.notices,
                  builder: (context, notices, _) => Column(
                    mainAxisSize: .min,
                    crossAxisAlignment: .stretch,
                    children: [
                      SizedBox(
                        height: WsMetrics.rowNav,
                        child: Row(
                          children: [
                            const SizedBox(width: WsMetrics.space2),
                            Text('Notifications', style: small),
                            const Spacer(),
                            InkButton(
                              onTap: () {
                                state.clearNotices();
                                widget.onClose();
                              },
                              child: Text('Clear all', style: small),
                            ),
                            const SizedBox(width: WsMetrics.space2),
                          ],
                        ),
                      ),
                      Flexible(
                        child: ListView(
                          shrinkWrap: true,
                          children: [
                            for (final notice in notices) ...[
                              Shortcuts(
                                shortcuts: activateKeys,
                                child: InkButton(
                                  onTap: () => setState(
                                    () =>
                                        _open = _open == notice ? null : notice,
                                  ),
                                  borderRadius: .circular(WsMetrics.radius),
                                  child: Ink(
                                    height: WsMetrics.rowNav,
                                    decoration: BoxDecoration(
                                      color: _open == notice ? ws.hover : null,
                                      borderRadius: .circular(WsMetrics.radius),
                                    ),
                                    child: Row(
                                      children: [
                                        const SizedBox(width: WsMetrics.space2),
                                        Icon(
                                          _mark(notice.level),
                                          size: 13,
                                          color: _tone(context, notice.level),
                                        ),
                                        const SizedBox(width: WsMetrics.space3),
                                        Expanded(
                                          child: OneLine(
                                            notice.text,
                                            const TextStyle(
                                              fontSize: WsMetrics.fsCompact,
                                            ),
                                          ),
                                        ),
                                        Text(
                                          formatClock(notice.at),
                                          style: small,
                                        ),
                                        const SizedBox(width: WsMetrics.space2),
                                      ],
                                    ),
                                  ),
                                ),
                              ),
                              if (_open == notice)
                                Container(
                                  margin: const .fromLTRB(
                                    WsMetrics.space7,
                                    WsMetrics.space1,
                                    WsMetrics.space2,
                                    WsMetrics.space2,
                                  ),
                                  padding: const .symmetric(
                                    horizontal: WsMetrics.space3,
                                    vertical: WsMetrics.space2,
                                  ),
                                  decoration: BoxDecoration(
                                    color: ws.subtle,
                                    borderRadius: .circular(WsMetrics.radius),
                                  ),
                                  child: Column(
                                    crossAxisAlignment: .start,
                                    spacing: WsMetrics.space2,
                                    children: [
                                      SelectableText(
                                        notice.text,
                                        style: monoStyle(
                                          context,
                                        ).copyWith(fontSize: WsMetrics.fsSmall),
                                      ),
                                      if (notice case Notice(
                                        until: _?,
                                        :final undo?,
                                      ))
                                        GhostButton(
                                          label: 'Undo',
                                          onPressed: undo,
                                        ),
                                      if (notice.open case final open?)
                                        GhostButton(
                                          label: notice.openLabel ?? 'Open',
                                          onPressed: () {
                                            widget.onClose();
                                            open();
                                          },
                                        ),
                                    ],
                                  ),
                                ),
                            ],
                          ],
                        ),
                      ),
                    ],
                  ),
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }
}
