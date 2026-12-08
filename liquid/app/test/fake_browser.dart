import 'package:flutter/material.dart';
import 'package:liquid/src/browser/browser_engine.dart';

class FakeBrowserEngine implements BrowserEngine {
  FakeBrowserEngine(this.report);

  final BrowserReport report;
  final loads = <Uri>[];
  final zooms = <double>[];
  var reloads = 0;
  var stops = 0;
  var backs = 0;
  var forwards = 0;
  var disposed = false;

  @override
  Widget get view => const SizedBox(key: Key('browser view'));

  @override
  Future<void> load(Uri url) async => loads.add(url);

  @override
  Future<void> reload() async => reloads++;

  @override
  Future<void> stop() async => stops++;

  @override
  Future<void> back() async => backs++;

  @override
  Future<void> forward() async => forwards++;

  @override
  Future<void> zoom(double factor) async => zooms.add(factor);

  @override
  void dispose() => disposed = true;

  void navigated(BrowserStatus status) => report(status);
}
