import 'package:flutter/material.dart';

import '../format.dart' show capitalized, dayAndClock;
import '../menu.dart';
import '../rust/api/database.dart';
import '../theme/light_seam.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'local_model.dart' show thisComputer, waitsForMemory;
import 'table_cells.dart';
import 'workspace_state.dart';

const filledByAi = 'Filled in by AI';

BridgeAiMark? markOn(BridgeRow row, String field) =>
    row.marks.where((mark) => mark.field == field).firstOrNull;

String computerNamed(String? name) => switch (name) {
  null || '' => 'another computer',
  final name => name,
};

bool isOpen(BridgeRow row, String field) => switch (markOn(row, field)?.state) {
  .unsure || .waits => true,
  _ => false,
};

String openText(BridgeAiMark mark) => mark.state != .waits
    ? 'Not sure'
    : mark.here
    ? 'Waits for AI'
    : 'Waits for ${computerNamed(mark.computer)}';

String markText(BridgeAiMark mark) => switch (mark.state) {
  .filled => 'by AI, ${dayAndClock(.fromMillisecondsSinceEpoch(mark.at))}',
  .unsure => 'AI was not sure enough',
  .waits when mark.here =>
    '${capitalized(thisComputer)} fills this in when its turn comes. You can '
        'also choose now.',
  .waits =>
    '${capitalized(computerNamed(mark.computer))} fills this in once Liquid is open there. You can also '
        'choose now.',
};

int? chanceOf(BridgeAiMark? mark, String option) => mark?.chances
    .where((chance) => chance.option == option)
    .firstOrNull
    ?.percent;

class const AiValue({
  super.key,
  required final WorkspaceState state,
  required final BridgeAiMark? mark,
  required final Widget child,
  final bool named = false,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final mark = this.mark;
    if (mark == null) return child;
    final faint = TextStyle(color: context.ws.textFaint);
    if (mark.state == .waits && mark.here) {
      return ListenableBuilder(
        listenable: state.localModel,
        builder: (context, _) => cellText(
          state.localModel.model?.stage == .waitsForMemory
              ? waitsForMemory
              : openText(mark),
          style: faint,
        ),
      );
    }
    if (mark.state != .filled) {
      return cellText(openText(mark), style: faint);
    }
    final seam = Tooltip(
      message: filledByAi,
      excludeFromSemantics: true,
      child: Semantics(
        hint: filledByAi,
        child: LightSeam(
          lights: state.seamLights,
          change: (id: mark.id, at: mark.at.toInt()),
          child: child,
        ),
      ),
    );
    if (!named) return seam;
    return Row(
      mainAxisSize: .min,
      spacing: WsMetrics.space3,
      children: [
        Flexible(child: seam),
        Text('by AI', style: faint),
      ],
    );
  }
}

class const MarkNote(final BridgeAiMark mark, {super.key})
    extends StatelessWidget {
  static double heightOf(BridgeAiMark mark) => mark.state == .waits ? 58 : 26;

  @override
  Widget build(BuildContext context) => Container(
    height: heightOf(mark),
    padding: const .symmetric(horizontal: WsMetrics.space3),
    alignment: .centerLeft,
    child: Text(
      markText(mark),
      maxLines: mark.state == .waits ? 3 : 1,
      overflow: .ellipsis,
      style: smallStyle(context.ws.textMuted),
    ),
  );
}

class const ChanceBar(final int percent, {super.key}) extends StatelessWidget {
  static const _width = 48.0;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Row(
      mainAxisSize: .min,
      spacing: WsMetrics.space2,
      children: [
        Container(
          width: _width,
          height: 4,
          alignment: .centerLeft,
          decoration: roundedBox(ws.border),
          child: Container(
            width: (_width * percent / 100).clamp(2, _width),
            decoration: roundedBox(ws.textFaint),
          ),
        ),
        SizedBox(
          width: 36,
          child: Text(
            '$percent %',
            textAlign: .right,
            style: smallStyle(ws.textMuted)
                .copyWith(fontFeatures: const [.tabularFigures()]),
          ),
        ),
      ],
    );
  }
}

MenuEntry markEntry(BridgeAiMark mark) => MenuWidget(MarkNote(mark));
