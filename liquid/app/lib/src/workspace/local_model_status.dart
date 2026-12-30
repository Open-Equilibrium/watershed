import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../format.dart' show capitalized, plural;
import '../rust/api/local_model.dart';
import '../theme/tokens.g.dart';
import 'confirm_danger.dart';
import 'local_model.dart';
import 'lookup.dart' show titled;

class const ModelAct(
  final String label,
  final FutureOr<void> Function() _run, {
  final bool main = false,
  final bool goesOn = false,
}) {
  void run() => unawaited(Future.value(_run()));
}

class const ModelStatus(
  final String title,
  final String text,
  final List<ModelAct> acts, {
  final bool warns = false,
  final double? bar,
  final String? line,
}) {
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
  final cancel = ModelAct('Cancel', local.remove);
  final again = ModelAct('Try again', local.load, goesOn: true);
  final remove = [if (onRemove != null) ModelAct('Remove…', onRemove)];
  final unfit = 'The local model cannot run on $thisComputer';
  final done = model.total == 0 ? 0.0 : model.loaded / model.total;
  if (local.keepsStopping && model.ready) {
    return ModelStatus(
      'The model keeps stopping',
      'New rows stay empty until it works again. Nothing you entered is '
          'affected.',
      [...remove, ModelAct('Try again', local.tryAgain, goesOn: true)],
      warns: true,
      line: 'The local model keeps stopping',
    );
  }
  return switch (model.stage) {
    .missing => ModelStatus(
      capitalized('on $thisComputer'),
      'Not downloaded.',
      [
        ModelAct(
          'Download ${gigabytes(model.bytes)}',
          local.load,
          main: true,
          goesOn: true,
        ),
      ],
      line: 'The local model is not downloaded',
    ),
    .loading => ModelStatus(
      'Downloading',
      '${loadedOf(model)}${_left(model.secondsLeft)}',
      [cancel, ModelAct('Pause', local.pause, goesOn: true)],
      bar: done,
      line: 'Local model, ${loadedOf(model)}, then it starts',
    ),
    .paused => ModelStatus(
      'Paused',
      '${loadedOf(model)} are kept.',
      [cancel, ModelAct('Resume', local.load, goesOn: true)],
      bar: done,
      line: 'Local model paused, ${loadedOf(model)}',
    ),
    .checking => ModelStatus(
      'Checking',
      'Liquid checks the file and tries the model once on $thisComputer.',
      [cancel],
      line: 'Checking the local model, then it starts',
    ),
    .interrupted => ModelStatus(
      'Download stopped',
      'The connection broke off. ${loadedOf(model)} are kept.',
      [cancel, again],
      warns: true,
      line: 'Download of the local model stopped',
    ),
    .noSpace => ModelStatus(
      'Not enough space',
      'It needs ${gigabytes(model.needs)}, and ${gigabytes(model.has)} are '
          'free on $thisComputer.',
      [again],
      warns: true,
      line:
          'The local model needs ${gigabytes(model.needs)}, and '
          '${gigabytes(model.has)} are free',
    ),
    .wrongFile => ModelStatus(
      'The file was not the right one',
      'It differs from the one Liquid expects. Liquid deleted it without '
          'opening it.',
      [ModelAct('Download again', local.load, goesOn: true)],
      warns: true,
      line: 'The local model’s file was not the right one',
    ),
    .removing => ModelStatus(
      'Removing',
      'This frees ${gigabytes(model.bytes)}.',
      [],
      line: 'Removing the local model',
    ),
    .ready => switch (model.update) {
      final update? => ModelStatus(
        'Ready, update available',
        '${gigabytes(update)}. It may sort differently. Your Automations stay '
            'on.',
        [...remove, ModelAct('Update', local.load)],
      ),
      null => ModelStatus('Ready', _pace(model.millisPerRow), remove),
    },
    .tooLittleMemory => ModelStatus(
      'Not possible on $thisComputer',
      'The local model needs ${memoryOf(model.needs)} of memory. '
          '${capitalized(thisComputer)} has ${memoryOf(model.has)}. '
          '$_elsewhere',
      const [],
      line: unfit,
    ),
    .noGraphics => ModelStatus(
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
    final confirmed = await confirmAction(
      context,
      title: 'Remove the local model from $thisComputer?',
      action: 'Remove',
      text:
          '${one ? names.single : '${names.take(names.length - 1).join(', ')} and ${names.last}'} '
          '${one ? 'uses' : 'use'} it. New rows then stay empty until '
          'someone fills them in. Values that are already filled in stay.',
    );
    if (!confirmed) return;
  }
  await local.remove();
}
