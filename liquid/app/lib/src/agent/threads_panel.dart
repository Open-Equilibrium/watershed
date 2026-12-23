import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../controls.dart';
import '../listening.dart';
import '../session/session_state.dart';
import '../session/thread_search.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/explorer.dart';
import '../workspace/workspace_state.dart';
import 'draft_rows.dart';
import 'side_row.dart';
import 'thread_card.dart';
import 'thread_list.dart';
import 'thread_menu.dart';
import 'thread_scope.dart';
import 'threads_section.dart';

class ThreadsPanel extends StatefulWidget {
  const ThreadsPanel({
    super.key,
    required this.state,
    required this.workspace,
    required this.onShow,
    required this.newThread,
    this.onMove,
    this.onProjectSettings,
  });

  final SessionState state;
  final WorkspaceState? workspace;
  final VoidCallback onShow;
  final Widget newThread;
  final void Function(HostThread listed)? onMove;
  final void Function(ProjectPlace project)? onProjectSettings;

  @override
  State<ThreadsPanel> createState() => _ThreadsPanelState();
}

const _forget = #forget;

typedef _Found = ({HostThread listed, MessageMatch? message});

class _ThreadsPanelState extends State<ThreadsPanel> with Listening {
  final _field = TextEditingController();
  final _focus = FocusNode();
  late final _messages = MessageSearch(widget.state);
  Object? _marked;

  SessionState get _state => widget.state;

  @override
  void initState() {
    super.initState();
    listen(_field, _typed);
    listen(_focus, _rebuild);
    listen(_messages, _rebuild);
    listen(_state.recent, _rebuild);
    listen(_state.sidebar, _rebuild);
    listen(_state.recentSearches, _rebuild);
    listen(_state.open, _widen);
  }

  @override
  void dispose() {
    super.dispose();
    _field.dispose();
    _focus.dispose();
    _messages.dispose();
  }

  void _rebuild() => setState(() {});

  void _widen() {
    final sidebar = _state.sidebar;
    final projects = sidebar.value.projects;
    if (projects.isEmpty) return;
    for (final listed in unscopedThreads(_state)) {
      final place = (address: listed.address, root: listed.root);
      if (_state.isOpenThread(listed) && !projects.contains(place)) {
        unawaited(sidebar.showProjects([...projects, place]));
      }
    }
  }

  void _typed() {
    _messages.search(_field.text);
    setState(() => _marked = null);
  }

  bool get _searching => _field.text.trim().isNotEmpty;

  bool get _offersRecent =>
      !_searching && _focus.hasFocus && _state.recentSearches.value.isNotEmpty;

  List<_Found> get _found {
    final candidates = visibleThreads(_state);
    final named = threadsNamed(_state, candidates, searchWords(_field.text));
    return [
      for (final listed in named) (listed: listed, message: null),
      for (final message in _messages.among(candidates))
        if (!named.contains(message.listed))
          (listed: message.listed, message: message),
    ];
  }

  void _use(String search) {
    _field.value = TextEditingValue(
      text: search,
      selection: TextSelection.collapsed(offset: search.length),
    );
    _focus.requestFocus();
  }

  void _forgetSearches() {
    _marked = null;
    _state.recentSearches.forget();
    _focus.requestFocus();
  }

  void _clear() {
    _state.recentSearches.remember(_field.text);
    _field.clear();
  }

  void _opened(_Found found) {
    _state.recentSearches.remember(_field.text);
    if (found.message case final message?) _messages.open(message);
    widget.onShow();
  }

  void _escape() => _searching ? _clear() : _focus.unfocus();

  void _step(int by) {
    final keys = _offersRecent
        ? <Object>[..._state.recentSearches.value, _forget]
        : <Object>[for (final found in _found) _keyOf(found.listed)];
    if (keys.isEmpty) return;
    final at = keys.indexOf(_marked ?? '');
    final from = at >= 0
        ? at
        : _offersRecent
        ? (by > 0 ? -1 : 0)
        : 0;
    setState(() => _marked = keys[(from + by) % keys.length]);
  }

  void _enter() {
    if (_field.value.isComposingRangeValid) return;
    if (_offersRecent) {
      return switch (_marked) {
        final String search => _use(search),
        _forget => _forgetSearches(),
        _ => null,
      };
    }
    if (!_searching) return;
    final found = _found;
    final chosen =
        found.where((one) => _keyOf(one.listed) == _marked).firstOrNull ??
        found.firstOrNull;
    if (chosen == null) {
      _state.recentSearches.remember(_field.text);
      return;
    }
    openCard(_state, chosen.listed, () => _opened(chosen));
  }

  static Object _keyOf(HostThread listed) =>
      (address: listed.address, id: listed.thread.id);

  @override
  Widget build(BuildContext context) => SliverMainAxisGroup(
    slivers: [
      SliverToBoxAdapter(
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            SidebarHeading('Threads', trailing: widget.newThread),
            CallbackShortcuts(
              bindings: {
                const SingleActivator(LogicalKeyboardKey.escape): _escape,
                const SingleActivator(LogicalKeyboardKey.arrowDown): () =>
                    _step(1),
                const SingleActivator(LogicalKeyboardKey.arrowUp): () =>
                    _step(-1),
              },
              child: Row(
                spacing: WsMetrics.space1,
                children: [
                  Expanded(
                    child: _SearchField(
                      controller: _field,
                      focus: _focus,
                      onClear: _clear,
                      onEnter: _enter,
                    ),
                  ),
                  ThreadScopeButton(state: _state),
                ],
              ),
            ),
            if (_offersRecent)
              _RecentSearches(
                searches: _state.recentSearches.value,
                marked: _marked,
                onUse: _use,
                onForget: _forgetSearches,
              )
            else if (!_searching)
              DraftRows(
                state: _state,
                shown: widget.workspace?.open.value == null,
                onShow: widget.onShow,
                onProjectSettings: widget.onProjectSettings,
              ),
          ],
        ),
      ),
      if (_searching)
        _results(context)
      else if (!_offersRecent)
        ThreadsSection(
          state: _state,
          workspace: widget.workspace,
          onShow: widget.onShow,
          onMove: widget.onMove,
        ),
    ],
  );

  Widget _results(BuildContext context) {
    final found = _found;
    if (found.isEmpty) {
      return SliverToBoxAdapter(
        child: _Note(
          _messages.pending
              ? 'Searching thread messages…'
              : _messages.failed
              ? "Couldn't search thread messages"
              : 'No threads found',
        ),
      );
    }
    final words = searchWords(_field.text);
    final marked = found.any((one) => _keyOf(one.listed) == _marked)
        ? _marked
        : _keyOf(found.first.listed);
    final open = widget.workspace?.open.value == null;
    return SliverList.builder(
      itemCount: found.length,
      findChildIndexCallback: (key) {
        final at = found.indexWhere(
          (one) => ValueKey(_keyOf(one.listed)) == key,
        );
        return at < 0 ? null : at;
      },
      itemBuilder: (context, index) {
        final one = found[index];
        return ThreadCard(
          key: ValueKey(_keyOf(one.listed)),
          state: _state,
          listed: one.listed,
          now: _state.clock(),
          selected: open && _state.isOpenThread(one.listed),
          marked: _keyOf(one.listed) == marked,
          excerpt: one.message == null
              ? null
              : (match: one.message!.match, words: words),
          onShow: () => _opened(one),
          onMove: widget.onMove,
        );
      },
    );
  }
}

class _SearchField extends StatelessWidget {
  const _SearchField({
    required this.controller,
    required this.focus,
    required this.onClear,
    required this.onEnter,
  });

  final TextEditingController controller;
  final FocusNode focus;
  final VoidCallback onClear;
  final VoidCallback onEnter;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Container(
      height: WsMetrics.rowSide,
      margin: const EdgeInsets.only(bottom: WsMetrics.space1),
      padding: const EdgeInsets.symmetric(horizontal: sideInset),
      decoration: ShapeDecoration(color: ws.subtle, shape: sideRowShape),
      child: Row(
        spacing: sideInset,
        children: [
          Icon(LucideIcons.search, size: WsMetrics.iconSm, color: ws.textFaint),
          Expanded(
            child: Semantics(
              label: 'Search threads',
              child: TextField(
                key: const Key('thread-search'),
                controller: controller,
                focusNode: focus,
                onSubmitted: (_) => onEnter(),
                onEditingComplete: () {},
                style: const TextStyle(fontSize: WsMetrics.fsCompact),
                decoration: const InputDecoration.collapsed(hintText: 'Search'),
              ),
            ),
          ),
          if (controller.text.isNotEmpty)
            LiquidIconButton(
              icon: LucideIcons.x,
              tooltip: 'Clear thread search',
              onPressed: onClear,
            ),
        ],
      ),
    );
  }
}

class _RecentSearches extends StatelessWidget {
  const _RecentSearches({
    required this.searches,
    required this.marked,
    required this.onUse,
    required this.onForget,
  });

  final List<String> searches;
  final Object? marked;
  final ValueChanged<String> onUse;
  final VoidCallback onForget;

  ShapeDecoration _decoration(WsPalette ws, Object row) => ShapeDecoration(
    color: row == marked ? ws.hover : null,
    shape: sideRowShape,
  );

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return TextFieldTapRegion(
      child: Semantics(
        label: 'Recent searches',
        container: true,
        explicitChildNodes: true,
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            for (final search in searches)
              Ink(
                decoration: _decoration(ws, search),
                child: SideLine(
                  onTap: () => onUse(search),
                  children: [
                    Expanded(
                      child: Text(
                        search,
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                      ),
                    ),
                    Icon(
                      LucideIcons.arrowUpLeft,
                      size: WsMetrics.iconSm,
                      color: ws.textFaint,
                    ),
                  ],
                ),
              ),
            Ink(
              decoration: _decoration(ws, _forget),
              child: SideLine(
                onTap: onForget,
                children: [
                  Expanded(
                    child: Text(
                      'Clear search history',
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: smallStyle(ws.textMuted),
                    ),
                  ),
                ],
              ),
            ),
          ],
        ),
      ),
    );
  }
}

class _Note extends StatelessWidget {
  const _Note(this.text);

  final String text;

  @override
  Widget build(BuildContext context) => Semantics(
    liveRegion: true,
    child: Padding(
      padding: const EdgeInsets.symmetric(
        horizontal: WsMetrics.space3,
        vertical: WsMetrics.space5,
      ),
      child: Text(
        text,
        textAlign: TextAlign.center,
        style: smallStyle(context.ws.textMuted),
      ),
    ),
  );
}
