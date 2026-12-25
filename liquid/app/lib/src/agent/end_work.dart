import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../format.dart';
import '../owned_subtree.dart';
import '../session/session_state.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

const lostTools =
    'Its current work and the messages already queued run with the earlier '
    'tools.';

String endingLabel(int threads, int messages) => [
  threads == 1 ? 'Stop' : 'Stop $threads threads',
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
    builder: (_) => LoadedDialog<List<ThreadQueue>, bool>(
      title: endingLabel(places.length, 0),
      load: load,
      onError: (error) =>
          state.notify(.error, 'Could not read the queued messages: $error'),
      builder: (context, queues) => _EndWork(queues),
    ),
  );
  if (confirmed == true) await state.endWork(await load);
}

class const _EndWork(final List<ThreadQueue> queues) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final text = DangerDialog.text(context);
    final messages = queues.fold(
      0,
      (sum, queue) => sum + queue.messages.length,
    );
    final label = endingLabel(queues.length, messages);
    final one = queues.length == 1;
    return DangerDialog(
      title: '$label?',
      action: label,
      children: [
        for (final (:at, messages: queued, results: _) in queues)
          Row(
            spacing: WsMetrics.space3,
            children: [
              Expanded(
                child: Text(
                  at.title,
                  maxLines: 1,
                  overflow: .ellipsis,
                  style: compactStyle(context.ws.text),
                ),
              ),
              Text(
                queued.isEmpty
                    ? 'Nothing queued'
                    : plural(queued.length, 'queued message'),
                style: text,
              ),
            ],
          ),
        Text(
          [
            'This ends ${one ? 'its' : 'their'} current work and closes an '
                'open question. ${one ? 'It has' : 'They have'} only '
                '${one ? 'its' : 'their'} new tools afterwards.',
            if (messages > 0) 'Deleted messages cannot be restored.',
            if (queues.any((queue) => queue.results.isNotEmpty))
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
                  focusable: true,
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
