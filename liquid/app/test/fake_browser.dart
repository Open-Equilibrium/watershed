import 'dart:async';
import 'dart:convert';
import 'dart:typed_data';

import 'package:flutter/material.dart';
import 'package:liquid/src/browser/browser_address.dart';
import 'package:liquid/src/browser/browser_engine.dart';
import 'package:liquid/src/browser/browser_failure.dart';
import 'package:liquid/src/browser/browser_pick.dart';

class FakeBrowserEngine(
  final BrowserReport report, [
  final BrowserPopupEngine? made,
  final String profile = 'default',
]) implements BrowserEngine {
  final loads = <Uri>[];
  final byPerson = <bool>[];
  final guesses = <bool>[];
  BrowserReach reach;
  int? _port;
  var commits = true;
  Uri? _shown;
  Uri? _drawn;
  final zooms = <double>[];
  final layouts = <double?>[];
  final finds = <(String, BrowserFindStep)>[];
  var clears = 0;
  var matchCount = 0;
  var _at = 0;
  final _pageMessages = StreamController<String>.broadcast();
  final _pickMessages = StreamController<String>.broadcast();
  final picks = <BrowserPickPalette>[];
  final tools = <BrowserPickTool>[];
  final styles = <(String, String)>[];
  var stopPicks = 0;
  var reloads = 0;
  var hardReloads = 0;
  var stops = 0;
  var backs = 0;
  var forwards = 0;
  var disposed = false;
  var cacheClears = 0;
  var cookieClears = 0;
  var inspections = 0;
  var opensInspector = true;
  Object? findError;
  Object? pickError;
  Object? inspectError;
  final appearances = <BrowserAppearance>[];
  final mutes = <bool>[];
  Object? muteError;
  final _audible = StreamController<bool>.broadcast();
  Object? snapshotError;
  var snapshots = 0;
  final crops = <({Rect crop, bool picking})>[];
  Completer<void>? snapshotGate;

  @override
  Widget get view => const SizedBox.expand(key: Key('browser view'));

  @override
  Future<void> limit(BrowserReach reach) async => this.reach = reach;

  @override
  Future<void> load(
    Uri url, {
    required bool person,
    bool guessed = false,
  }) async {
    guesses.add(guessed);
    loads.add(_shown = url);
    byPerson.add(person);
    if (person || reach == null) _port = loopbackPortOf(url);
    if (!commits) return;
    scheduleMicrotask(() => navigated(BrowserStatus(url: url, loading: true)));
  }

  @override
  Future<void> reload() async => reloads++;

  @override
  Future<void> reloadFromOrigin() async => hardReloads++;

  @override
  Future<void> stop() async => stops++;

  @override
  Future<void> back() async => backs++;

  @override
  Future<void> forward() async => forwards++;

  @override
  Future<void> zoom(double factor) async => zooms.add(factor);

  @override
  Future<void> layout(double? width) async => layouts.add(width);

  @override
  Future<BrowserFind> find(String query, BrowserFindStep step) async {
    if (findError case final error?) throw error;
    finds.add((query, step));
    if (step == .fresh) {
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
  Future<void> clearCache() async => cacheClears++;

  @override
  Future<void> clearCookies() async => cookieClears++;

  @override
  Future<bool> inspect() async {
    if (inspectError case final error?) throw error;
    inspections++;
    return opensInspector;
  }

  @override
  Future<void> appearance(BrowserAppearance appearance) async =>
      appearances.add(appearance);

  @override
  Stream<bool> get audible => _audible.stream;

  void sound({required bool on}) => _audible.add(on);

  @override
  Future<void> mute({required bool on}) async {
    mutes.add(on);
    if (muteError case final error?) throw error;
  }

  @override
  Future<Uint8List> snapshot([Rect? crop]) async {
    if (crop != null) {
      crops.add((crop: crop, picking: stopPicks < picks.length));
    }
    await snapshotGate?.future;
    if (snapshotError case final error?) throw error;
    snapshots++;
    return .fromList([137, 80, 78, 71]);
  }

  final _requests = StreamController<BrowserRequest>.broadcast(sync: true);
  final downloads = <Uri>[];
  var focuses = 0;

  @override
  Stream<BrowserRequest> get requests => _requests.stream;

  void ask(BrowserRequest request) => _requests.add(request);

  @override
  var windows = 0;

  BrowserPopup popup(
    String? url, {
    String? asking,
    bool window = false,
    int? relayPort,
  }) {
    final popup = BrowserPopup(
      url: url == null ? null : Uri.parse(url),
      asking: asking == null ? _shown : Uri.parse(asking),
      window: window,
      relayPort: relayPort ?? _port,
      engine: made ?? FakeBrowserEngine.new,
    );
    ask(popup);
    if (popup.place == .window) windows++;
    return popup;
  }

  @override
  Future<void> download(Uri url) async => downloads.add(url);

  @override
  Future<void> focus() async => focuses++;

  final separates = <(bool, String?)>[];
  Object? separateError;
  void Function(bool open)? onSeparate;
  final _separateClosed = StreamController<void>.broadcast();

  @override
  Future<void> separate({required bool open, String? title}) async {
    onSeparate?.call(open);
    if (separateError case final error?) throw error;
    separates.add((open, title));
  }

  @override
  Stream<void> get separateClosed => _separateClosed.stream;

  void closeSeparate() => _separateClosed.add(null);

  @override
  void dispose() => disposed = true;

  @override
  Stream<String> get pageMessages => _pageMessages.stream;

  @override
  Future<void> startPick(BrowserPickPalette palette) async {
    if (pickError case final error?) throw error;
    picks.add(palette);
  }

  @override
  Future<void> stopPick() async => stopPicks++;

  @override
  Future<void> pickTool(BrowserPickTool tool) async => tools.add(tool);

  @override
  Future<void> pickStyle(String property, String value) async =>
      styles.add((property, value));

  @override
  Stream<String> get pickMessages => _pickMessages.stream;

  void postPick(String message) => _pickMessages.add(message);

  void postFromPage(String message) => _pageMessages.add(message);

  void navigated(BrowserStatus status) {
    _shown = status.url ?? _shown;
    _drawn = status.url ?? _drawn;
    report(_limited(status));
  }

  BrowserStatus _limited(BrowserStatus status) => BrowserStatus(
    url: status.url,
    wished: status.wished,
    loading: status.loading,
    canGoBack: status.canGoBack,
    canGoForward: status.canGoForward,
    title: status.title,
    failure: status.failure,
    reach: reach,
    wishedReach: status.wishedReach,
  );

  void finished(BrowserStatus status) =>
      report(_limited(status), finished: true);

  void failed(
    Uri url, {
    required int code,
    String description = '',
    BrowserReach wishedReach,
  }) => report(
    BrowserStatus(
      url: _drawn,
      wished: url,
      failure: browserFailureOf(code, description),
      reach: reach,
      wishedReach: wishedReach,
    ),
    finished: true,
  );
}

const testPalette = (accent: Color(0xFF0064D2), onAccent: Color(0xFFFFFFFF));

Map<String, Object?> pickedElement({
  String tag = 'h1',
  Map<String, Object?> rect = const {
    'x': 8,
    'y': 16,
    'width': 200,
    'height': 40,
  },
  Object? selector,
  Object? styles,
}) => {
  'tagName': tag,
  'htmlPreview': '<$tag>Docs</$tag>',
  'rect': rect,
  'selector': ?selector,
  'styles': ?styles,
};

const pickedRect = {'x': 40, 'y': 60, 'width': 120, 'height': 80};

String pickSelection({
  String pageTitle = 'Docs',
  List<Object?>? elements,
  List<Object?> regions = const [],
  List<Object?> strokes = const [],
  Object tool = 'select',
  List<Object?> styleChanges = const [],
  Map<String, Object?>? style,
}) => jsonEncode({
  'type': 'selection',
  'pageTitle': pageTitle,
  'tool': tool,
  'elements': elements ?? [pickedElement()],
  'regions': regions,
  'strokes': strokes,
  'styleChanges': styleChanges,
  'style': style,
});
