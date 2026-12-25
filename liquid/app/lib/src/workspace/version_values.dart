import 'package:flutter/material.dart';
import 'package:intl/intl.dart';

import '../controls.dart';
import '../format.dart';
import '../rust/api/versions.dart';
import '../theme/text_figures.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

class const VersionValues({
  super.key,
  required final int at,
  required final Map<String, String> named,
  required final Future<BridgeEarlierResult> Function(String formula) earlier,
  required super.child,
}) extends InheritedWidget {
  static VersionValues? maybeOf(BuildContext context) =>
      context.dependOnInheritedWidgetOfExactType();

  @override
  bool updateShouldNotify(VersionValues old) =>
      at != old.at || named != old.named;

  String nameOf(String formula) => named[formula] ?? formula;

  String get then {
    final time = DateTime.fromMillisecondsSinceEpoch(at);
    return calendarDay(time) == calendarDay(.now())
        ? 'at ${formatClock(time)}'
        : 'on ${DateFormat.yMMMd('en_US').format(time)}';
  }
}

class const ValueCard({
  super.key,
  required final VersionValues values,
  required final String formula,
  required final String shown,
}) extends StatefulWidget {
  @override
  State<ValueCard> createState() => _ValueCardState();
}

class _ValueCardState() extends State<ValueCard> {
  Future<BridgeEarlierResult>? _earlier;

  String _reason(BridgeEarlierResult result) => switch (result.kind) {
    .shown => '',
    .deleted => 'what it is calculated from was deleted',
    .notKept => 'earlier versions of “${result.text}” were deleted',
    .outside =>
      '“${result.text}” is a Source, and Liquid keeps no earlier versions '
          'of it',
  };

  Widget _line(String when, String result, {bool strong = false}) => Row(
    spacing: WsMetrics.space4,
    children: [
      Expanded(child: Text(when, style: compactStyle(context.ws.textMuted))),
      Expanded(
        child: Text(
          result,
          textAlign: .end,
          style: compactStyle(
            context.ws.text,
            strong ? WsMetrics.fwSemibold : null,
          ).tabular,
        ),
      ),
    ],
  );

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final VersionValues(:then, :nameOf, :earlier) = widget.values;
    return Container(
      key: const Key('value card'),
      width: 320,
      padding: const .all(WsMetrics.space4),
      decoration: roundedBox(
        ws.surface,
        border: ws.border,
      ).copyWith(boxShadow: ws.shadow),
      child: Column(
        mainAxisSize: .min,
        crossAxisAlignment: .stretch,
        spacing: WsMetrics.space3,
        children: [
          Container(
            padding: const .symmetric(
              horizontal: WsMetrics.space3,
              vertical: WsMetrics.space1,
            ),
            decoration: roundedBox(ws.recess),
            child: Text(nameOf(widget.formula), style: monoStyle(context)),
          ),
          _line('Today', widget.shown.isEmpty ? '–' : widget.shown),
          if (_earlier case final earlier?)
            FutureBuilder(
              future: earlier,
              builder: (context, answer) => switch (answer) {
                AsyncSnapshot(:final data?) when data.kind == .shown => _line(
                  capitalized(then),
                  data.text,
                  strong: true,
                ),
                AsyncSnapshot(:final data?) => Text(
                  'The result $then can’t be calculated: ${_reason(data)}.',
                  style: compactStyle(ws.textMuted),
                ),
                AsyncSnapshot(hasError: true) => Text(
                  'Liquid did not calculate this result.',
                  style: compactStyle(ws.danger),
                ),
                _ => const LoadingRow(),
              },
            )
          else
            Align(
              alignment: .centerStart,
              child: SecondaryButton(
                label: 'Show the result $then',
                onPressed: () => setState(() {
                  _earlier = earlier(widget.formula);
                }),
              ),
            ),
        ],
      ),
    );
  }
}
