import 'dart:ffi';
import 'dart:io';

import 'package:ffi/ffi.dart';

const _shortest = 5;
const _longest = 100;
const _languages = 100;
const _edge = 2;
const _kept = 4000;

abstract interface class Hyphens() {
  static final Hyphens system = Platform.isMacOS ? _AppleHyphens() : _None();

  List<int> of(String word, String language);
}

final class _None() implements Hyphens {
  @override
  List<int> of(String word, String language) => const [];
}

typedef _Text = Pointer<Void> Function(Pointer<Void>, Pointer<Uint16>, int);
typedef _NativeText = Pointer<Void> Function(
  Pointer<Void>,
  Pointer<Uint16>,
  Long,
);
typedef _Locale = Pointer<Void> Function(Pointer<Void>, Pointer<Void>);
typedef _Knows = int Function(Pointer<Void>);
typedef _NativeKnows = Uint8 Function(Pointer<Void>);
typedef _Free = void Function(Pointer<Void>);
typedef _NativeFree = Void Function(Pointer<Void>);

final class _Range() extends Struct {
  @Long()
  external int from;
  @Long()
  external int length;
}

typedef _Before = int Function(
  Pointer<Void>,
  int,
  _Range,
  int,
  Pointer<Void>,
  Pointer<Uint32>,
);
typedef _NativeBefore = Long Function(
  Pointer<Void>,
  Long,
  _Range,
  UnsignedLong,
  Pointer<Void>,
  Pointer<Uint32>,
);

final class _AppleHyphens() implements Hyphens {
  final _system = DynamicLibrary.process();
  final _locales = <String, Pointer<Void>>{};
  final _known = <(String, String), List<int>>{};

  late final _text = _system.lookupFunction<_NativeText, _Text>(
    'CFStringCreateWithCharacters',
  );
  late final _locale = _system.lookupFunction<_Locale, _Locale>(
    'CFLocaleCreate',
  );
  late final _knows = _system.lookupFunction<_NativeKnows, _Knows>(
    'CFStringIsHyphenationAvailableForLocale',
  );
  late final _before = _system.lookupFunction<_NativeBefore, _Before>(
    'CFStringGetHyphenationLocationBeforeIndex',
  );
  late final _free = _system.lookupFunction<_NativeFree, _Free>('CFRelease');

  Pointer<Void> _made(String text) => using((arena) {
    final units = arena<Uint16>(text.length);
    units.asTypedList(text.length).setAll(0, text.codeUnits);
    return _text(nullptr, units, text.length);
  });

  Pointer<Void> _localeOf(String language) {
    final name = _made(language);
    final locale = _locale(nullptr, name);
    _free(name);
    if (_knows(locale) != 0) return locale;
    _free(locale);
    return nullptr;
  }

  @override
  List<int> of(String word, String language) {
    if (word.length < _shortest ||
        word.length > _longest ||
        language.isEmpty ||
        language.length > 40) {
      return const [];
    }
    final english = language.toLowerCase().startsWith('en');
    if (english && word[0] != word[0].toLowerCase()) return const [];
    if (_known.length > _kept) _known.clear();
    return _known[(word, language)] ??= _found(word, language);
  }

  List<int> _found(String word, String language) {
    if (_locales.length >= _languages && !_locales.containsKey(language)) {
      final oldest = _locales.remove(_locales.keys.first)!;
      if (oldest != nullptr) _free(oldest);
    }
    final locale = _locales[language] ??= _localeOf(language);
    if (locale == nullptr) return const [];
    final text = _made(word);
    final range = Struct.create<_Range>()
      ..from = 0
      ..length = word.length;
    final found = <int>[];
    var at = word.length - _edge + 1;
    while (at > _edge) {
      at = _before(text, at, range, 0, locale, nullptr);
      if (at < _edge) break;
      found.add(at);
    }
    _free(text);
    return found.reversed.toList();
  }
}
