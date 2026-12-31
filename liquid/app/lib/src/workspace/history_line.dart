import 'package:flutter/material.dart';

import '../addressed_text.dart';
import '../controls.dart';
import '../format.dart';
import '../rust/api/history.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'history_words.dart';

const _pause = Duration(minutes: 5);
const _clockWidth = 44.0;

class const HistoryLine(
  final List<BridgeEntry> entries, {
  final bool inside = false,
}) {
  BridgeEntry get first => entries.first;

  bool get folded => entries.length > 1;

  (String, bool) get id => (first.actions.first, inside);

  List<String> get actions => [for (final entry in entries) ...entry.actions];

  String get title =>
      folded ? '${first.title} and ${entries.length - 1} more' : first.title;

  String get times => {
    formatClock(timeOf(entries.last)),
    formatClock(timeOf(first)),
  }.join(' to ');
}

List<HistoryLine> historyLines(
  List<BridgeEntry> entries, {
  required bool folded,
}) {
  final lines = <List<BridgeEntry>>[];
  for (final entry in entries) {
    if (folded && lines.isNotEmpty && _together(lines.last.last, entry)) {
      lines.last.add(entry);
    } else {
      lines.add([entry]);
    }
  }
  return [for (final line in lines) HistoryLine(line)];
}

bool _together(BridgeEntry newer, BridgeEntry older) {
  final (from, to) = (timeOf(older), timeOf(newer));
  return newer.actor == older.actor &&
      _plain(newer) &&
      _plain(older) &&
      calendarDay(from) == calendarDay(to) &&
      to.difference(from) < _pause;
}

bool _plain(BridgeEntry entry) =>
    entry.revertable &&
    !entry.toReview &&
    entry.keptBy == null &&
    !entry.undone;

class const HistoryRow({
  super.key,
  required final HistoryLine line,
  required final String by,
  required final String? hostId,
  required final String? review,
  required final bool chosen,
  required final bool focused,
  required final bool? open,
  required final VoidCallback onTap,
  required final VoidCallback onFold,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final entry = line.first;
    final faint = smallStyle(ws.textFaint);
    final off = entry.purged || entry.undone;
    final by = AddressedText(
      [if (!line.inside) this.by, if (line.folded) line.times].join(' · '),
      maxLines: 1,
      overflow: .ellipsis,
      style: faint,
    );
    final row = Container(
      margin: .only(left: line.inside ? _clockWidth : 0),
      padding: const .fromLTRB(
        WsMetrics.space3,
        WsMetrics.space2,
        WsMetrics.space2,
        WsMetrics.space2,
      ),
      decoration: roundedBox(chosen ? ws.selected : null),
      child: Row(
        crossAxisAlignment: .start,
        spacing: WsMetrics.space1,
        children: [
          SizedBox(
            width: _clockWidth,
            child: Text(formatClock(timeOf(entry)), style: faint),
          ),
          Expanded(
            child: Column(
              crossAxisAlignment: .start,
              spacing: 2,
              children: [
                Text(
                  line.title,
                  maxLines: 2,
                  overflow: .ellipsis,
                  style: TextStyle(color: off ? ws.textFaint : ws.text),
                ),
                if (!line.inside || entry.undone || review != null)
                  Row(
                    spacing: WsMetrics.space3,
                    children: [
                      Flexible(
                        child: hostId == null
                            ? by
                            : Tooltip(message: 'Host ID: $hostId', child: by),
                      ),
                      if (entry.undone) Text('Undone', style: faint),
                      if (review case final review?)
                        Container(
                          padding: const .symmetric(horizontal: 6),
                          decoration: roundedBox(
                            entry.toReview ? ws.accentSubtle : ws.subtle,
                          ),
                          child: Text(
                            review,
                            style: smallStyle(
                              entry.toReview ? ws.accent : ws.textMuted,
                            ),
                          ),
                        ),
                    ],
                  ),
              ],
            ),
          ),
          if (open case final open?)
            ExcludeFocus(
              child: LiquidIconButton(
                icon: open ? LucideIcons.chevronDown : LucideIcons.chevronRight,
                tooltip: open
                    ? 'Show as one line'
                    : 'Show the ${line.entries.length} changes',
                onPressed: onFold,
              ),
            ),
        ],
      ),
    );
    return Semantics(
      container: true,
      excludeSemantics: true,
      button: true,
      selected: chosen,
      focusable: true,
      focused: focused,
      expanded: open,
      label: [
        '${formatClock(timeOf(entry))}, ${line.title}',
        'by ${this.by}',
        if (review case final review?) lowerFirst(review),
        if (entry.undone) 'undone',
      ].join(', '),
      onTap: onTap,
      onExpand: open == false ? onFold : null,
      onCollapse: open == true ? onFold : null,
      child: FocusRing(
        shown:
            focused &&
            FocusManager.instance.highlightMode ==
                FocusHighlightMode.traditional,
        shape: RoundedRectangleBorder(
          borderRadius: .circular(WsMetrics.radius),
        ),
        child: InkWell(
          canRequestFocus: false,
          borderRadius: .circular(WsMetrics.radius),
          onTap: onTap,
          child: row,
        ),
      ),
    );
  }
}
