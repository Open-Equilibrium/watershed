import 'package:flutter/material.dart';

import '../controls.dart';
import '../format.dart';
import '../menu.dart';
import '../owned_subtree.dart';
import '../rust/api/cells.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'field_panel.dart';
import 'lookup.dart';

const _empty = BridgePasteAnswer(kind: .empty);

String _quoted(BridgePasteQuestion question, {required int most}) {
  final shown = question.examples.take(most).map((text) => '“$text”').toList();
  final rest = question.count - shown.length;
  return rest > 0
      ? '${shown.join(', ')} and ${grouped(rest)} more'
      : shown.join(', ');
}

String misfitText(BridgePasteQuestion question, int rows) {
  final several = question.count > 1;
  final of = rows == 1
      ? _quoted(question, most: 1)
      : '${grouped(question.count)} of ${grouped(rows)}';
  final examples = rows == 1 ? '' : ': ${_quoted(question, most: 2)}';
  final are = several ? 'are' : 'is';
  return switch (question.problem) {
    .noNumber => '$of $are no number$examples',
    .otherCurrency =>
      '$of ${several ? 'have' : 'has'} another currency$examples',
    .noDate => '$of $are no date$examples',
    .noCheck => '$of $are neither yes nor no$examples',
    .tooManyOptions =>
      '$of would make more options than a field holds$examples',
    .tooManyValues => '$of hold more values than a cell takes$examples',
    .fromOutside =>
      '$of came from outside and cannot name a new option$examples',
    .noTable => '$of cannot be linked, as the field has no Table$examples',
    .noFile => '$of $are no file$examples',
    .missing =>
      '${_quoted(question, most: 2)} $are not in ${titled(question.table)}',
    .several =>
      '${_quoted(question, most: 1)} is in ${titled(question.table)} '
          '${switch (question.rows.length) {
            0 => 'more than once',
            2 => 'twice',
            final times => '$times times',
          }}',
  };
}

List<(BridgePasteAnswer, String)> answersTo(BridgePasteQuestion question) => [
  if (question.asText case final name?)
    (const BridgePasteAnswer(kind: .asText), 'Add as text in “$name”'),
  if (question.mayAdd)
    (
      const BridgePasteAnswer(kind: .addRows),
      question.count == 1 ? 'Add as a row' : 'Add as rows',
    ),
  for (final row in question.rows)
    (BridgePasteAnswer(kind: .row, row: row.row), titled(row.name)),
  (_empty, question.problem == .noFile ? 'Leave as it is' : 'Leave empty'),
];

IconData _iconOf(BridgePasteMisfit problem) => switch (problem) {
  .noNumber || .otherCurrency => LucideIcons.hash,
  .noDate => LucideIcons.calendar,
  .noCheck => LucideIcons.squareCheck,
  .tooManyOptions ||
  .tooManyValues ||
  .fromOutside => LucideIcons.circleChevronDown,
  .noFile => ShownKind.file.icon,
  .noTable || .missing || .several => LucideIcons.link,
};

Future<List<BridgePasteAnswer>?> askMisfits(
  BuildContext context,
  BridgePasteAsked asked, {
  required String action,
  bool again = false,
}) => showOwnedDialog<List<BridgePasteAnswer>>(
  context: context,
  builder: (_) => PasteQuestions(asked: asked, action: action, again: again),
);

class const PasteQuestions({
  super.key,
  required final BridgePasteAsked asked,
  required final String action,
  final bool again = false,
}) extends StatefulWidget {
  @override
  State<PasteQuestions> createState() => _PasteQuestionsState();
}

class _PasteQuestionsState() extends State<PasteQuestions> {
  late final _answers = [
    for (final question in widget.asked.questions) answersTo(question).first.$1,
  ];

  Widget _question(BuildContext context, int at) {
    final ws = context.ws;
    final question = widget.asked.questions[at];
    final answers = answersTo(question);
    final given = _answers[at];
    void give(BridgePasteAnswer answer) =>
        setState(() => _answers[at] = answer);
    return Column(
      crossAxisAlignment: .start,
      spacing: WsMetrics.space2,
      children: [
        Text.rich(
          TextSpan(
            children: [
              WidgetSpan(
                alignment: .middle,
                child: Padding(
                  padding: const .only(right: WsMetrics.space2),
                  child: Icon(
                    _iconOf(question.problem),
                    size: 14,
                    color: ws.textFaint,
                  ),
                ),
              ),
              TextSpan(
                text: '${titled(question.field)}  ',
                style: const TextStyle(fontWeight: WsMetrics.fwSemibold),
              ),
              TextSpan(
                text: misfitText(question, widget.asked.rows),
                style: TextStyle(color: ws.textMuted),
              ),
            ],
          ),
          style: compactStyle(ws.text),
        ),
        if (question.rows.isEmpty)
          Segments(
            options: answers,
            selected: given,
            onSelect: give,
            wrap: true,
          )
        else
          MenuButton<BridgePasteAnswer>(
            onSelected: give,
            fromChecked: true,
            entries: (choose) => [
              for (final (answer, label) in answers)
                MenuRow(
                  label: label,
                  checked: answer == given,
                  onTap: () => choose(answer),
                ),
            ],
            trigger: (open) => GhostButton(
              label: answers.firstWhere((known) => known.$1 == given).$2,
              onPressed: open ?? () {},
            ),
          ),
      ],
    );
  }

  @override
  Widget build(BuildContext context) {
    final asked = widget.asked;
    final values = asked.questions.fold(
      0,
      (sum, question) => sum + question.count,
    );
    return ActionDialog(
      title:
          '${counted(values, 'value')} ${values == 1 ? 'does' : 'do'} not fit',
      actions: [
        PrimaryButton(
          label: '${widget.action} ${counted(asked.rows, 'row')}',
          onPressed: () => Navigator.of(context).pop(_answers),
        ),
      ],
      children: [
        if (widget.again)
          Text(
            'The Table changed meanwhile, so please look again.',
            style: compactStyle(context.ws.text),
          ),
        for (var at = 0; at < asked.questions.length; at++)
          _question(context, at),
        Text(
          [
            if (asked.fitting > 0)
              '${counted(asked.fitting, 'row')} '
                  '${asked.fitting == 1 ? 'fits as it is' : 'fit as they are'}.',
            'Nothing is written yet.',
          ].join(' '),
          style: compactStyle(context.ws.textMuted),
        ),
      ],
    );
  }
}
