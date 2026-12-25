import 'dart:async';

import 'package:flutter/material.dart';
import 'package:intl/intl.dart';

import '../controls.dart';
import '../format.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/region.dart' show daysIn;
import 'page_notice.dart';

String activityTime(BuildContext context, String at) {
  final time = DateTime.tryParse(at)?.toLocal();
  if (time == null) return at;
  final locale = daysIn(context);
  final days = time.year == DateTime.now().year
      ? DateFormat.MMMd(locale)
      : DateFormat.yMMMd(locale);
  return '${days.format(time)}, ${formatClock(time)}';
}

abstract class GitListState<W extends StatefulWidget>() extends State<W> {
  SessionState get session;
  late final pages = session.gitPages();
  Timer? _search;

  @override
  void dispose() {
    cancelSearch();
    pages.close();
    super.dispose();
  }

  void cancelSearch() => _search?.cancel();

  Widget searchField(
    String items,
    ValueChanged<String> apply, {
    TextEditingController? controller,
    String suffix = '',
  }) {
    final ws = context.ws;
    return SizedBox(
      width: 220,
      child: TextField(
        key: Key('$items search'),
        controller: controller,
        onChanged: (text) {
          cancelSearch();
          _search = Timer(const Duration(milliseconds: 300), () {
            if (mounted) apply(text.trim());
          });
        },
        style: TextStyle(fontSize: WsMetrics.fsProse, color: ws.text),
        decoration: .collapsed(
          hintText: 'Search $items$suffix',
          hintStyle: TextStyle(color: ws.textFaint),
        ),
      ),
    );
  }

  Widget page({
    required String title,
    required VoidCallback onClose,
    required Widget body,
    VoidCallback? back,
    List<Widget> actions = const [],
    List<Widget>? filters,
  }) {
    final ws = context.ws;
    return ColoredBox(
      color: ws.card,
      child: Column(
        crossAxisAlignment: .stretch,
        children: [
          Container(
            height: 38,
            padding: const .symmetric(horizontal: WsMetrics.space4),
            decoration: ruledBox(ws),
            child: Row(
              spacing: WsMetrics.space2,
              children: [
                if (back != null)
                  LiquidIconButton(
                    icon: LucideIcons.arrowLeft,
                    tooltip: 'Back to the list',
                    onPressed: back,
                  ),
                Text(
                  title,
                  style: TextStyle(
                    fontWeight: WsMetrics.fwMedium,
                    color: ws.text,
                  ),
                ),
                const Spacer(),
                ...actions,
                LiquidIconButton(
                  icon: LucideIcons.x,
                  tooltip: 'Close',
                  onPressed: onClose,
                ),
              ],
            ),
          ),
          if (filters != null)
            Padding(
              padding: const .all(WsMetrics.space4),
              child: Wrap(
                spacing: WsMetrics.space2,
                runSpacing: WsMetrics.space2,
                crossAxisAlignment: .center,
                children: filters,
              ),
            ),
          Expanded(child: body),
        ],
      ),
    );
  }

  Widget listing<T>(
    Future<T?> future,
    String items,
    Widget Function(T) buildList,
  ) => FutureBuilder<T?>(
    future: future,
    builder: (context, snapshot) {
      if (snapshot.connectionState != .done) {
        return const PageNotice('Loading…');
      }
      final data = snapshot.data;
      return data == null
          ? PageNotice('Could not list $items.')
          : buildList(data);
    },
  );
}

class const GitSummaryRow({
  super.key,
  required final VoidCallback onTap,
  required final String title,
  required final List<String> metadata,
  required final String updated,
  final Icon? icon,
  final Widget? check,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final time = DateTime.tryParse(updated);
    final heading = Text(
      title,
      maxLines: 1,
      overflow: .ellipsis,
      style: compactStyle(ws.text, WsMetrics.fwMedium),
    );
    final meta = Text(
      [
        ...metadata,
        if (time != null) formatAgo(time.millisecondsSinceEpoch, .now()),
      ].join(' · '),
      maxLines: 1,
      overflow: .ellipsis,
      style: smallStyle(ws.textMuted),
    );
    return InkWell(
      onTap: onTap,
      hoverColor: ws.hover,
      child: Padding(
        padding: const .symmetric(
          horizontal: WsMetrics.space4,
          vertical: WsMetrics.space2,
        ),
        child: Column(
          crossAxisAlignment: .start,
          children: icon == null
              ? [heading, meta]
              : [
                  Row(
                    spacing: WsMetrics.space2,
                    children: [
                      icon!,
                      Expanded(child: heading),
                      ?check,
                    ],
                  ),
                  Padding(padding: const .only(left: 24), child: meta),
                ],
        ),
      ),
    );
  }
}

class const LoadMoreRow({
  super.key,
  required final bool loading,
  required final String? failed,
  required final VoidCallback onLoad,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: .start,
    children: [
      if (failed case final failed?)
        Padding(
          padding: const .symmetric(horizontal: WsMetrics.space4),
          child: Text(
            failed.isEmpty ? 'The next page failed.' : failed,
            style: smallStyle(context.ws.danger),
          ),
        ),
      Padding(
        padding: const .symmetric(horizontal: WsMetrics.space2),
        child: GhostButton(
          label: loading
              ? 'Loading…'
              : failed != null
              ? 'Retry'
              : 'Load more',
          onPressed: onLoad,
        ),
      ),
    ],
  );
}

class const GitProblem(final String text, {super.key}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Padding(
    padding: const .symmetric(
      horizontal: WsMetrics.space4,
      vertical: WsMetrics.space2,
    ),
    child: Text(text, style: smallStyle(context.ws.textMuted)),
  );
}
