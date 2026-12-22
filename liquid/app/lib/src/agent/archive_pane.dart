import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../format.dart';
import '../session/projects.dart';
import '../session/session_state.dart';
import '../shortcuts/keymap.dart' show escapeKey;
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'session_menus.dart';

class ArchivedThreadsPane extends StatefulWidget {
  const ArchivedThreadsPane({super.key, required this.state});

  final SessionState state;

  @override
  State<ArchivedThreadsPane> createState() => _ArchivedThreadsPaneState();
}

class _ArchivedThreadsPaneState extends State<ArchivedThreadsPane> {
  final _search = TextEditingController();
  final _focus = FocusNode(debugLabel: 'archive search');

  SessionState get _state => widget.state;

  @override
  void dispose() {
    _search.dispose();
    _focus.dispose();
    super.dispose();
  }

  void _clear() {
    _search.clear();
    _focus.requestFocus();
  }

  bool _matches(HostThread listed) {
    final subject = [
      listed.thread.title,
      ?listed.thread.branch,
      _state.hostNameOf(listed.address),
      if (!_state.isNoProject(listed)) listed.root,
    ].join('\n').toLowerCase();
    return _search.text
        .toLowerCase()
        .split(RegExp(r'\s+'))
        .every(subject.contains);
  }

  Widget _message(String title, String text) {
    final ws = context.ws;
    return Center(
      child: Column(
        mainAxisSize: MainAxisSize.min,
        children: [
          Text(title, style: TextStyle(color: ws.text)),
          const SizedBox(height: WsMetrics.space2),
          Text(text, style: TextStyle(color: ws.textMuted)),
        ],
      ),
    );
  }

  Widget _searchField() => CallbackShortcuts(
    bindings: {if (_search.text.isNotEmpty) escapeKey: _clear},
    child: TextField(
      key: const Key('archive search'),
      controller: _search,
      focusNode: _focus,
      decoration: InputDecoration(
        hintText: 'Search archived threads',
        isDense: true,
        suffixIcon: _search.text.isEmpty
            ? null
            : LiquidIconButton(
                icon: LucideIcons.x,
                tooltip: 'Clear search',
                onPressed: _clear,
              ),
      ),
    ),
  );

  Widget _row(HostThread listed) => Padding(
    padding: const EdgeInsets.symmetric(vertical: WsMetrics.space2),
    child: Row(
      children: [
        Expanded(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text(
                listed.thread.title,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
              ),
              Text(
                [
                  _state.hostNameOf(listed.address),
                  if (!_state.isNoProject(listed)) projectName(listed.root),
                  if (listed.thread.updatedMs case final updated?)
                    'Updated ${formatAgo(updated, DateTime.now())}',
                ].join(' · '),
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: smallStyle(context.ws.textMuted),
              ),
            ],
          ),
        ),
        SecondaryButton(
          label: 'Unarchive',
          onPressed: () => unawaited(_state.archive(listed, archived: false)),
        ),
        const SizedBox(width: WsMetrics.space2),
        LiquidIconButton(
          icon: LucideIcons.trash,
          tooltip: 'Delete',
          semanticsLabel: 'Delete ${listed.thread.title}',
          onPressed: () =>
              unawaited(confirmDeleteSession(context, _state, listed)),
        ),
      ],
    ),
  );

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: Listenable.merge([_state.recent, _search]),
    builder: (context, _) {
      final archived = [
        for (final listed in _state.recent.value)
          if (listed.thread.archived) listed,
      ];
      if (archived.isEmpty) {
        return _message(
          'No archived threads',
          'Threads you archive stay here and can be restored at any time.',
        );
      }
      final found = archived.where(_matches).toList();
      return Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Padding(
            padding: const EdgeInsets.fromLTRB(
              WsMetrics.space4,
              WsMetrics.space4,
              WsMetrics.space4,
              0,
            ),
            child: _searchField(),
          ),
          Expanded(
            child: found.isEmpty
                ? _message(
                    'No matching archived threads',
                    'Try another title, project, or agent host.',
                  )
                : ListView(
                    padding: const EdgeInsets.all(WsMetrics.space4),
                    children: [for (final listed in found) _row(listed)],
                  ),
          ),
        ],
      );
    },
  );
}
