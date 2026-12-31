import 'dart:async';
import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:liquid/src/workspace/app_view.dart';
import 'package:liquid/src/workspace/render/render_acts.dart';
import 'package:liquid/src/workspace/render/render_stage.dart';

import 'app_lab_measure.dart';
import 'app_lab_pages.dart';
import 'app_lab_trial.dart';
import 'app_lab_workspace.dart';

Future<void> main(List<String> args) async {
  try {
    if (args.first == 'trial') {
      await trial();
    } else if (args.first == 'pages') {
      await drawPages();
    } else {
      await _run(args).timeout(const Duration(seconds: 60));
    }
  } on Object catch (error, stack) {
    stderr.writeln(error is String ? error : '$error\n$stack');
    exit(1);
  }
  exit(0);
}

Future<void> _run(List<String> args) async {
  final [mode, folder, ...options] = args;
  String option(String name, String fallback) {
    final at = options.indexOf('--$name');
    return at < 0 ? fallback : options[at + 1];
  }

  final speak = options.contains('--speak');
  WidgetsFlutterBinding.ensureInitialized();
  if (speak) SemanticsBinding.instance.ensureSemantics();
  final workspace = await LabWorkspace.start(folder);
  final app = AppView(workspace, page: '', block: '', refused: stderr.writeln);
  final opened = Stopwatch()..start();
  app.open();
  final stage = RenderStage(
    app: app,
    dark: options.contains('--dark'),
    reduced: options.contains('--reduced'),
    width: double.parse(option('width', '760')),
    full: mode != 'measure',
  );
  runApp(stage.widget);
  final view = await shownView(app);
  if (mode == 'measure') {
    stdout.writeln(
      await measure(view, workspace, opened, int.parse(option('seconds', '8'))),
    );
    return;
  }
  final acts = RenderActs(view, stage.scroll);
  await acts.act('wait:${option('wait', '0.8')}');
  for (final step in option('do', '').split(';')) {
    if (step.isNotEmpty) await acts.act(step.trim());
  }
  if (app.error case final error?) throw 'The App failed: $error';
  if (speak) _spoken().forEach(stdout.writeln);
  await _shoot(stage, option('out', ''));
  final wide = widerThanApp(view).take(5);
  if (wide.isNotEmpty) stdout.writeln('wider than the App: ${wide.join(', ')}');
}

Future<void> _shoot(RenderStage stage, String out) async {
  await WidgetsBinding.instance.endOfFrame;
  final (picture, image) = await stage.picture();
  File(out)
    ..parent.createSync(recursive: true)
    ..writeAsBytesSync(picture);
  stdout.writeln('wrote $out (${image.width} × ${image.height})');
}

List<String> _spoken() {
  final lines = <String>[];
  void visit(SemanticsNode node) {
    final data = node.getSemanticsData();
    final flags = data.flagsCollection;
    final roles = [
      if (flags.isButton) 'button',
      if (flags.isHeader) 'heading',
      if (flags.isImage) 'image',
      if (flags.isTextField) 'text field',
      if (data.hasAction(.tap)) 'can be pressed',
    ].join(', ');
    if (data.label.isNotEmpty || roles.isNotEmpty) {
      lines.add('said: ${data.label} ${data.hint} ${data.value} [$roles]');
    }
    node.debugListChildrenInOrder(.traversalOrder).forEach(visit);
  }

  for (final view in RendererBinding.instance.renderViews) {
    final root = view.owner?.semanticsOwner?.rootSemanticsNode;
    if (root != null) visit(root);
  }
  return lines;
}
