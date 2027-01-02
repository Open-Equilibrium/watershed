import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../format.dart';
import '../owned_subtree.dart';
import '../session/session_state.dart';
import '../text.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

const lostTools =
    'Its current work and the messages already queued run with the earlier '
    'tools.';

String endingLabel(int threads, int messages, {bool alone = true}) => [
  threads == 1 && alone ? 'Stop' : 'Stop ${plural(threads, 'thread')}',
  if (messages > 0) 'delete ${plural(messages, 'message')}',
].join(' and ');

Future<void> showEndWork(
  BuildContext context,
  SessionState state,
  List<ThreadAt> places,
) async {
  final load = state.queuesOf(places);
  final confirmed = await showOwnedDialog<bool>(
    context: context,
    builder: (_) => LoadedDialog<ThreadQueues, bool>(
      title: endingLabel(places.length, 0),
      load: load,
      builder: (context, queues) => _EndWork(queues),
    ),
  );
  if (confirmed != true) return;
  final queues = await load;
  if (places.any(
    (at) =>
        state.environmentOf(at.address) != at.environment &&
        state.answers(at.address),
  )) {
    final current = [
      for (final at in state.reachingLostTools)
        if (places.any(
          (old) =>
              old.address == at.address &&
              old.root == at.root &&
              old.thread == at.thread,
        ))
          at,
    ];
    if (context.mounted && current.isNotEmpty) {
      await showEndWork(context, state, current);
    } else {
      state.notify(
        .warning,
        'Another agent host answers at this address now. Nothing was stopped.',
      );
    }
    return;
  }
  await state.endWork(queues);
}

class const _EndWork(final ThreadQueues queues) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final text = DangerDialog.text(context);
    final (:read, :unread) = queues;
    final messages = read.fold(0, (sum, queue) => sum + queue.messages.length);
    final losesResults = read.any((queue) => queue.results.isNotEmpty);
    final label = endingLabel(read.length, messages, alone: unread.isEmpty);
    final one = read.length == 1;
    Widget row(ThreadAt at, String state) => Row(
      spacing: WsMetrics.space3,
      children: [
        Expanded(child: OneLine(at.title, compactStyle(context.ws.text))),
        Text(state, style: text),
      ],
    );
    return DangerDialog(
      title: read.isEmpty ? 'Nothing can be stopped now' : '$label?',
      action: read.isEmpty ? null : label,
      cancelFirst: messages > 0 || losesResults,
      children: [
        for (final (:at, messages: queued, results: _) in read)
          row(
            at,
            queued.isEmpty
                ? 'Nothing queued'
                : plural(queued.length, 'queued message'),
          ),
        for (final (:at, error: _) in unread) row(at, 'Could not be read'),
        if (unread.isNotEmpty)
          Text(
            'What could not be read goes on with its earlier tools. '
            '${messageOf(unread.first.error)}',
            style: text,
          ),
        if (read.isNotEmpty)
          Text(
            [
              'This ends ${one ? 'its' : 'their'} current work and closes an '
                  'open question. ${one ? 'It has' : 'They have'} only '
                  '${one ? 'its' : 'their'} new tools afterwards.',
              if (messages > 0) 'Deleted messages cannot be restored.',
              if (losesResults)
                'Results of background tasks that wait in the queue are lost '
                    'too.',
            ].join(' '),
            style: text,
          ),
      ],
    );
  }
}

class const LostToolsNotice(final SessionState state, {super.key})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: .merge([state.recent, state.hostProblems]),
    builder: (context, _) {
      final places = state.reachingLostTools;
      if (places.isEmpty) return const SizedBox.shrink();
      final one = places.length == 1;
      return Padding(
        padding: const .fromLTRB(
          WsMetrics.space4,
          WsMetrics.space4,
          WsMetrics.space4,
          0,
        ),
        child: Center(
          child: ConstrainedBox(
            constraints: const BoxConstraints(maxWidth: readingWidth),
            child: WarningNotice(
              one
                  ? '“${places.single.title}” still reaches tools it lost. '
                        '$lostTools'
                  : '${places.length} threads still reach tools they lost. '
                        'Their current work and the messages already queued run '
                        'with the earlier tools.',
              actions: [
                SecondaryButton(
                  key: const Key('end work everywhere'),
                  label: '${endingLabel(places.length, 0)}…',
                  onPressed: () =>
                      unawaited(showEndWork(context, state, places)),
                ),
              ],
            ),
          ),
        ),
      );
    },
  );
}
