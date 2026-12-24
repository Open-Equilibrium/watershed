import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter/widgets.dart';

import '../app_view.dart';
import '../css/css_files.dart';
import '../css/css_ink.dart';
import '../css/css_limits.dart';
import 'render_acts.dart';
import 'render_link.dart';
import 'render_stage.dart';

const renderFlag = '--render-app';

String noted(String notice) => switch (notice) {
  boxesCut ||
  canvasCut => '$notice The limit is $maxWork drawing steps at once.',
  _ => notice,
};

Future<void> renderApp() async {
  AwakeBinding();
  final (first, lines) = (Completer<String>(), StreamController<String>());
  stdin
      .transform(utf8.decoder)
      .transform(const LineSplitter())
      .listen(
        (line) => first.isCompleted ? lines.add(line) : first.complete(line),
        onDone: () => exit(1),
      );
  Map<String, Object?> answer;
  try {
    final options = jsonDecode(await first.future) as Map<String, Object?>;
    answer = await _drawn(RenderLink(lines.stream, stdout.writeln), options);
  } on Object catch (error) {
    answer = {'error': '$error'};
  }
  stdout.writeln(jsonEncode(answer));
  await stdout.flush();
  exit(0);
}

Future<Map<String, Object?>> _drawn(
  RenderLink link,
  Map<String, Object?> options,
) async {
  final notes = <String>[];
  final app = AppView(
    link,
    page: '',
    block: '',
    refused: (notice) => notes.add(noted(notice)),
  )..open();
  final stage = RenderStage(
    app: app,
    dark: options['dark'] == true,
    reduced: options['reduced'] == true,
    width: (options['width']! as num).toDouble(),
  );
  runApp(stage.widget);
  final view = await shownView(app);
  final acts = RenderActs(view, stage.scroll, given: link.given);
  fileDialog = (types, {required many}) async {
    notes.add('a press asked for a file; choose one with file:Label>path');
    return const [];
  };
  for (final step in ['wait:${options['wait']}', ...options['do']! as List]) {
    await acts.act('$step');
    await link.answered();
  }
  if (app.error case final error?) throw 'The App failed: $error';
  await WidgetsBinding.instance.endOfFrame;
  final (picture, image) = await stage.picture();
  final wide = widerThanApp(view).take(5);
  return {
    'picture': base64Encode(picture),
    'width': image.width,
    'height': image.height,
    'notes': [
      ...notes,
      if (wide.isNotEmpty) 'wider than the App: ${wide.join(', ')}',
    ],
  };
}
