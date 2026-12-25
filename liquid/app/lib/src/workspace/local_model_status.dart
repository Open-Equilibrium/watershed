import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../format.dart' show capitalized, plural;
import '../owned_subtree.dart';
import '../rust/api/local_model.dart';
import '../theme/tokens.g.dart';
import 'local_model.dart';
import 'lookup.dart' show titled;

typedef ModelAct = ({String label, VoidCallback run, bool main, bool goesOn});

typedef ModelStatus = ({
  String title,
  String text,
  bool warns,
  double? bar,
  List<ModelAct> acts,
  String? line,
});

extension GoingOn on ModelStatus {
  ModelAct? get next => acts.where((act) => act.goesOn).firstOrNull;
}

String _left(int? seconds) => switch (seconds) {
  null => '',
  < 60 => ', less than a minute left',
  final seconds => ', about ${plural((seconds / 60).round(), 'minute')} left',
};

String _pace(int? millis) => switch (millis) {
  null => 'Fills in rows one after the other.',
  < 1500 => 'About 1 second for each row.',
  final millis => 'About ${(millis / 1000).round()} seconds for each row.',
};

ModelStatus modelStatus(
  LocalModelState local,
  BridgeLocalModel model, {
  VoidCallback? onRemove,
}) {
  ModelAct act(
    String label,
    FutureOr<void> Function() run, {
    bool main = false,
    bool goesOn = false,
  }) => (
    label: label,
    run: () => unawaited(Future.value(run())),
    main: main,
    goesOn: goesOn,
  );
  final cancel = act('Cancel', local.remove);
  final again = act('Try again', local.load, goesOn: true);
  final remove = [if (onRemove != null) act('Remove…', onRemove)];
  ModelStatus at(
    String title,
    String text,
    List<ModelAct> acts, {
    bool warns = false,
    double? bar,
    String? line,
  }) => (
    title: title,
    text: text,
    warns: warns,
    bar: bar,
    acts: acts,
    line: line,
  );
  final unfit = 'The local model cannot run on $thisComputer';
  final done = model.total == 0 ? 0.0 : model.loaded / model.total;
  if (local.keepsStopping && model.ready) {
    return at(
      'The model keeps stopping',
      'New rows stay empty until it works again. Nothing you entered is '
          'affected.',
      [...remove, act('Try again', local.tryAgain, goesOn: true)],
      warns: true,
      line: 'The local model keeps stopping',
    );
  }
  return switch (model.stage) {
    .missing => at(capitalized('on $thisComputer'), 'Not downloaded.', [
      act(
        'Download ${gigabytes(model.bytes)}',
        local.load,
        main: true,
        goesOn: true,
      ),
    ], line: 'The local model is not downloaded'),
    .loading => at(
      'Downloading',
      '${loadedOf(model)}${_left(model.secondsLeft)}',
      [cancel, act('Pause', local.pause, goesOn: true)],
      bar: done,
      line: 'Local model, ${loadedOf(model)}, then it starts',
    ),
    .paused => at(
      'Paused',
      '${loadedOf(model)} are kept.',
      [cancel, act('Resume', local.load, goesOn: true)],
      bar: done,
      line: 'Local model paused, ${loadedOf(model)}',
    ),
    .checking => at(
      'Checking',
      'Liquid checks the file and tries the model once on $thisComputer.',
      [cancel],
      line: 'Checking the local model, then it starts',
    ),
    .waitsForMemory => at(
      waitsForMemory,
      'Other programs use the memory of $thisComputer now. The local model '
      'goes on by itself once they need less.',
      remove,
      line: 'The local model waits for free memory',
    ),
    .interrupted => at(
      'Download stopped',
      'The connection broke off. ${loadedOf(model)} are kept.',
      [cancel, again],
      warns: true,
      line: 'Download of the local model stopped',
    ),
    .noSpace => at(
      'Not enough space',
      'It needs ${gigabytes(model.needs)}, and ${gigabytes(model.has)} are '
          'free on $thisComputer.',
      [again],
      warns: true,
      line:
          'The local model needs ${gigabytes(model.needs)}, and '
          '${gigabytes(model.has)} are free',
    ),
    .wrongFile => at(
      'The file was not the right one',
      'It differs from the one Liquid expects. Liquid deleted it without '
          'opening it.',
      [act('Download again', local.load, goesOn: true)],
      warns: true,
      line: 'The local model’s file was not the right one',
    ),
    .removing => at(
      'Removing',
      'This frees ${gigabytes(model.bytes)}.',
      [],
      line: 'Removing the local model',
    ),
    .ready => switch (model.update) {
      final update? => at(
        'Ready, update available',
        '${gigabytes(update)}. It may sort differently. Your Automations stay '
            'on.',
        [...remove, act('Update', local.load)],
      ),
      null => at('Ready', _pace(model.millisPerRow), remove),
    },
    .tooLittleMemory => at(
      'Not possible on $thisComputer',
      'The local model needs ${memoryOf(model.needs)} of memory. '
          '${capitalized(thisComputer)} has ${memoryOf(model.has)}. '
          '$_elsewhere',
      const [],
      line: unfit,
    ),
    .noGraphics => at(
      'Not possible on $thisComputer',
      'It has no graphics chip the model can use. Each row would take 20 '
          'seconds or more. $_elsewhere',
      const [],
      line: unfit,
    ),
  };
}

const _elsewhere =
    'You can use it on another computer; its values appear here too.';

class const ModelButtons(final List<ModelAct> acts, {super.key})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Wrap(
    spacing: WsMetrics.space2,
    runSpacing: WsMetrics.space2,
    children: [
      for (final act in acts)
        act.main
            ? PrimaryButton(label: act.label, onPressed: act.run)
            : SecondaryButton(label: act.label, onPressed: act.run),
    ],
  );
}

Future<void> removeLocalModel(
  BuildContext context,
  LocalModelState local,
) async {
  final users = local.users;
  if (users.isNotEmpty) {
    final names = [for (final user in users) '“${titled(user.setup.name)}”'];
    final one = names.length == 1;
    final confirmed = await showOwnedDialog<bool>(
      context: context,
      builder: (context) => ActionDialog(
        title: 'Remove the local model from $thisComputer?',
        cancelled: false,
        actions: [
          PrimaryButton(
            label: 'Remove',
            onPressed: () => Navigator.of(context).pop(true),
          ),
        ],
        children: [
          Text(
            '${one ? names.single : '${names.take(names.length - 1).join(', ')} and ${names.last}'} '
            '${one ? 'uses' : 'use'} it. New rows then stay empty until '
            'someone fills them in. Values that are already filled in stay.',
            style: DangerDialog.text(context),
          ),
        ],
      ),
    );
    if (confirmed != true) return;
  }
  await local.remove();
}
