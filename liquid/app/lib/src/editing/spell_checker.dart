import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

typedef Misspelling = ({TextRange range, String? language});

final checker = SpellChecker();

class SpellChecker() extends ChangeNotifier with WidgetsBindingObserver {
  this {
    WidgetsBinding.instance.addObserver(this);
    unawaited(refresh());
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    if (state == .resumed) unawaited(refresh());
  }

  static const _channel = OptionalMethodChannel('liquid/spelling');
  var enabled = false;
  String? install;
  var _learnByLanguage = false;
  Map<String, String> languages = {};
  Map<String, String> preferred = {};

  Future<T?> _call<T>(String method, [Object? arguments]) async {
    try {
      return await _channel.invokeMethod<T>(method, arguments);
    } on PlatformException {
      return null;
    }
  }

  Future<void> refresh() async {
    final settings = await _call<Map>('settings');
    if (settings == null) return;
    final next = (settings['languages'] as Map).cast<String, String>();
    final on = next.isNotEmpty && settings['enabled'] == true;
    final order = (settings['preferred'] as List?)?.cast<String>() ?? next.keys;
    _learnByLanguage = settings['learnByLanguage'] == true;
    final help = settings['install'] as String?;
    if (install == help &&
        enabled == on &&
        mapEquals(next, languages) &&
        listEquals(preferred.keys.toList(), order.toList())) {
      return;
    }
    preferred = {for (final id in order) id: next[id]!};
    install = help;
    languages = next;
    enabled = on;
    notifyListeners();
  }

  Future<void> enable(bool on) async {
    await _call<void>('enable', on);
    await refresh();
  }

  Future<void> open() => _call<void>('open');

  Future<void> learn(String word, String? language) async {
    await _call<void>(
      'learn',
      _learnByLanguage ? {'text': word, 'language': language} : word,
    );
    notifyListeners();
  }

  bool available(String? language) =>
      enabled && (language == null || languages.containsKey(language));

  Future<List<Misspelling>> check(String text, String? language) async {
    final hits = await _call<List>('check', {
      'text': text,
      'language': language,
    });
    return [
      for (final hit in hits ?? const [])
        if (hit case [int start, int end, ...final rest]
            when 0 <= start && start < end && end <= text.length)
          (
            range: TextRange(start: start, end: end),
            language: rest.firstOrNull as String? ?? language,
          ),
    ];
  }

  Future<List<String>> guesses(String word, String? language) async =>
      (await _call<List>('guesses', {
        'text': word,
        'language': language,
      }))?.cast<String>() ??
      [];
}
