part of 'automation_editor.dart';

String lastRun(BridgeLastRun? last) {
  if (last == null) return 'Not run yet';
  final at = DateTime.fromMillisecondsSinceEpoch(last.at.toInt() * 1000);
  String rows(int count, String verb) =>
      '$verb $count ${count == 1 ? 'row' : 'rows'}';
  final did = [
    if (last.filled > 0)
      '${rows(last.filled.toInt(), 'filled in')} with AI'
          '${last.unsure > 0 ? ', ${last.unsure} not sure' : ''}'
    else if (last.unsure > 0)
      'AI was not sure in ${plural(last.unsure.toInt(), 'row')}',
    if (last.assigned > 0)
      [
        rows(last.assigned.toInt(), 'assigned'),
        if (last.threads == 1)
          'to one thread'
        else if (last.threads > 1)
          'to ${last.threads} threads',
      ].join(' '),
    if (last.set_ > 0) rows(last.set_.toInt(), 'set'),
    if (last.changed > 0) rows(last.changed.toInt(), 'changed'),
    if (last.added > 0) rows(last.added.toInt(), 'added'),
    if (last.pages > 0)
      'created ${last.pages} ${last.pages == 1 ? 'Page' : 'Pages'}',
    if (last.kept > 0)
      'left ${last.kept} ${last.kept == 1 ? 'Page' : 'Pages'} with text as it was',
    if (last.notified > 0)
      '${last.notified} ${last.notified == 1 ? 'notification' : 'notifications'}',
    if (last.skipped > 0) skippedSteps(last.skipped.toInt()),
  ];
  return [
    dayAndClock(at),
    if (last.stopped case final reason?)
      'stopped: $reason'
    else if (did.isEmpty)
      'changed nothing'
    else
      did.join(' · '),
  ].join(' · ');
}

class const _Attention({required final BridgeAttention attention})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final reason = switch (attention) {
      BridgeAttention(kind: .tableDeleted, :final table) =>
        'Turned off: its Table “$table” was deleted. Choose another Table, '
            'then turn it on.',
      BridgeAttention(kind: .templateDeleted, :final page) =>
        'Turned off: its template “$page” was deleted. Choose another '
            'template, then turn it on.',
      BridgeAttention(
        kind: .optionRemoved,
        :final table,
        :final field,
        :final option,
      ) =>
        'Turned off: the option “$option” of “$field” in “$table” was removed, '
            'with the conditions and actions that used it. Choose another '
            'option where one is missing, then turn it on.',
      BridgeAttention(kind: .fieldChanged, :final table, :final field) =>
        'Turned off: its field “$field” of “$table” was changed, so conditions '
            'or changes that use it no longer fit. Choose them again or remove '
            'them, then turn it on.',
      BridgeAttention(:final table, :final field) =>
        'Turned off: its field “$field” of “$table” was removed, with the '
            'conditions and actions that used it. Choose another field where '
            'one is missing, then turn it on.',
    };
    return WarningNotice(reason);
  }
}

class const _Facts({required final List<(String, Widget)> facts})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Column(
      crossAxisAlignment: .stretch,
      spacing: WsMetrics.space2,
      children: [
        for (final (label, value) in facts)
          Row(
            children: [
              SizedBox(
                width: 120,
                child: Text(label, style: TextStyle(color: ws.textMuted)),
              ),
              Expanded(child: value),
            ],
          ),
      ],
    );
  }
}

class const _Within(final List<Widget> lines) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Padding(
    padding: .only(
      left: narrowWindow(context) ? 0 : _Line.keywordWidth,
      top: WsMetrics.space2,
    ),
    child: Column(
      crossAxisAlignment: .stretch,
      spacing: WsMetrics.space2,
      children: lines,
    ),
  );
}

class const _Line({
  required final String keyword,
  required final List<Widget> children,
  final VoidCallback? onRemove,
  final String? removeKey,
}) extends StatelessWidget {
  static const keywordWidth = 64.0;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final narrow = narrowWindow(context);
    return DefaultTextStyle.merge(
      style: TextStyle(fontSize: WsMetrics.fsProse, color: ws.text),
      child: Flex(
        direction: narrow ? .vertical : .horizontal,
        mainAxisSize: narrow ? .min : .max,
        crossAxisAlignment: .start,
        children: [
          SizedBox(
            width: keywordWidth,
            height: narrow ? (keyword.isEmpty ? 0 : 24) : tokenHeight,
            child: Align(
              alignment: .centerLeft,
              child: Text(
                keyword,
                style: TextStyle(
                  color: ws.textMuted,
                  fontWeight: WsMetrics.fwSemibold,
                ),
              ),
            ),
          ),
          Flexible(
            fit: narrow ? .loose : .tight,
            child: Wrap(
              spacing: WsMetrics.space2,
              runSpacing: WsMetrics.space2,
              crossAxisAlignment: .center,
              children: [
                ...children,
                if (onRemove case final remove?)
                  Tooltip(
                    message: 'Remove',
                    child: InkButton(
                      key: Key(removeKey ?? 'remove'),
                      borderRadius: .circular(WsMetrics.radius),
                      onTap: remove,
                      child: SizedBox.square(
                        dimension: tokenHeight,
                        child: Icon(
                          LucideIcons.x,
                          size: 14,
                          color: ws.textFaint,
                        ),
                      ),
                    ),
                  ),
              ],
            ),
          ),
        ],
      ),
    );
  }
}
