import 'dart:async';

import 'package:flutter/material.dart';
import 'package:liquid/src/browser/browser_engine.dart';

class FakeBrowserEngine implements BrowserEngine {
  FakeBrowserEngine(this.report);

  final BrowserReport report;
  final loads = <Uri>[];
  final zooms = <double>[];
  final finds = <(String, BrowserFindStep)>[];
  var clears = 0;
  var matchCount = 0;
  var _at = 0;
  final _pageMessages = StreamController<String>.broadcast();
  var reloads = 0;
  var stops = 0;
  var backs = 0;
  var forwards = 0;
  var disposed = false;

  @override
  Widget get view => const SizedBox.expand(key: Key('browser view'));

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
  Future<BrowserFind> find(String query, BrowserFindStep step) async {
    finds.add((query, step));
    if (step == BrowserFindStep.fresh) {
      _at = 0;
    } else if (matchCount > 0) {
      _at = (_at + step.delta + matchCount) % matchCount;
    }
    return BrowserFind(
      active: matchCount == 0 ? 0 : _at + 1,
      matches: matchCount,
    );
  }

  @override
  Future<void> clearFind() async => clears++;

  @override
  void dispose() => disposed = true;

  @override
  Stream<String> get pageMessages => _pageMessages.stream;

  void postFromPage(String message) => _pageMessages.add(message);

  void navigated(BrowserStatus status) => report(status);
}
