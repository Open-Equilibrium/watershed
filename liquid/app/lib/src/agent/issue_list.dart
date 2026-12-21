import 'dart:async';

import 'package:flutter/material.dart';
import 'package:intl/intl.dart';

import '../controls.dart';
import '../diff/review_styles.dart';
import '../format.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

String activityTime(String at) {
  final time = DateTime.tryParse(at)?.toLocal();
  return time == null ? at : DateFormat('MMM d, HH:mm').format(time);
}

abstract class GitListState<W extends StatefulWidget> extends State<W> {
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

  Future<T?> readDetail<T>(Future<T> read, String item) => read.then<T?>(
    (detail) => detail,
    onError: (Object error) {
      session.notify(NoticeLevel.error, 'Could not read this $item. $error');
      return null;
    },
  );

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
        decoration: InputDecoration.collapsed(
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
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Container(
            height: 38,
            padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space4),
            decoration: BoxDecoration(
              border: Border(bottom: BorderSide(color: ws.border)),
            ),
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
              padding: const EdgeInsets.all(WsMetrics.space4),
              child: Wrap(
                spacing: WsMetrics.space2,
                runSpacing: WsMetrics.space2,
                crossAxisAlignment: WrapCrossAlignment.center,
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
      if (snapshot.connectionState != ConnectionState.done) {
        return const GitNotice('Loading…');
      }
      final data = snapshot.data;
      return data == null
          ? GitNotice('Could not list $items.')
          : buildList(data);
    },
  );
}

class GitSummaryRow extends StatelessWidget {
  const GitSummaryRow({
    super.key,
    required this.onTap,
    required this.title,
    required this.metadata,
    required this.updated,
    this.icon,
    this.check,
  });
  final VoidCallback onTap;
  final String title;
  final List<String> metadata;
  final String updated;
  final Icon? icon;
  final Icon? check;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final time = DateTime.tryParse(updated);
    final heading = Text(
      title,
      maxLines: 1,
      overflow: TextOverflow.ellipsis,
      style: ws.reviewTitle,
    );
    final meta = Text(
      [
        ...metadata,
        if (time != null)
          formatAgo(time.millisecondsSinceEpoch, DateTime.now()),
      ].join(' · '),
      maxLines: 1,
      overflow: TextOverflow.ellipsis,
      style: ws.reviewMeta,
    );
    return InkWell(
      onTap: onTap,
      hoverColor: ws.hover,
      child: Padding(
        padding: const EdgeInsets.symmetric(
          horizontal: WsMetrics.space4,
          vertical: WsMetrics.space2,
        ),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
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
                  Padding(
                    padding: const EdgeInsets.only(left: 24),
                    child: meta,
                  ),
                ],
        ),
      ),
    );
  }
}

class GitNotice extends StatelessWidget {
  const GitNotice(this.text, {super.key});

  final String text;

  @override
  Widget build(BuildContext context) => Center(
    child: Padding(
      padding: const EdgeInsets.all(WsMetrics.space4),
      child: Text(text, style: TextStyle(color: context.ws.textMuted)),
    ),
  );
}

class GitProblem extends StatelessWidget {
  const GitProblem(this.text, {super.key});

  final String text;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.symmetric(
      horizontal: WsMetrics.space4,
      vertical: WsMetrics.space2,
    ),
    child: Text(text, style: context.ws.reviewMeta),
  );
}
