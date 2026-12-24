import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';

import '../random_hex.dart';

const browserProfileNameMax = 48;
const browserProfilesMax = 24;
const browserPlainMax = 500;
const browserProfilesNeed =
    'Browser profiles and Incognito need macOS 14 or later.';

@immutable
class const BrowserProfile(final String id, final String name) {
  static const standard = BrowserProfile('default', 'Default');
  static const incognito = BrowserProfile('incognito', 'Incognito');
}

final _ownId = RegExp(
  r'^[\da-f]{8}-[\da-f]{4}-[\da-f]{4}-[\da-f]{4}-[\da-f]{12}$',
);

@immutable
class const BrowserProfiles({
  final List<BrowserProfile> own = const [],
  final String _start = 'default',
  final List<String> leaving = const [],
  final Map<String, List<String>> _plain = const {},
}) {
  factory BrowserProfiles.fromJson(Object? json) {
    if (json is! Map<String, Object?>) return const BrowserProfiles();
    final own = <String, BrowserProfile>{};
    for (final profile in _list(json['own'])) {
      if (profile case {'id': final String id, 'name': final String name}
          when _ownId.hasMatch(id) && _nameOf(name).isNotEmpty) {
        own[id] ??= BrowserProfile(id, _nameOf(name));
      }
    }
    return BrowserProfiles(
      own: [...own.values.take(browserProfilesMax)],
      start: switch (json['start']) {
        final String start => start,
        _ => BrowserProfile.standard.id,
      },
      leaving: [
        for (final id in _list(json['leaving']).whereType<String>())
          if (_ownId.hasMatch(id) && !own.containsKey(id)) id,
      ],
      plain: {
        if (json['plain'] case final Map<String, Object?> plain)
          for (final MapEntry(key: id, value: hosts) in plain.entries)
            if (id == BrowserProfile.standard.id || own.containsKey(id))
              id: _latest(_list(hosts).whereType<String>()),
      },
    );
  }

  static final supported = ValueNotifier(true);

  static List<Object?> _list(Object? json) => json is List ? json : const [];

  static List<String> _latest(Iterable<String> hosts) {
    final kept = {
      for (final host in hosts)
        if (host.isNotEmpty) host,
    };
    return [...kept.skip(math.max(0, kept.length - browserPlainMax))];
  }

  static String _nameOf(String text) {
    final name = text.trim();
    return name.length <= browserProfileNameMax
        ? name
        : name.substring(0, browserProfileNameMax).trim();
  }

  List<BrowserProfile> get kept => [.standard, if (supported.value) ...own];

  List<BrowserProfile> get all => [
    .standard,
    if (supported.value) ...[.incognito, ...own],
  ];

  String get start => kept.any((profile) => profile.id == _start)
      ? _start
      : BrowserProfile.standard.id;

  bool get full => own.length >= browserProfilesMax;

  bool has(String id) => all.any((profile) => profile.id == id);

  String nameOf(String id) =>
      all.where((profile) => profile.id == id).firstOrNull?.name ??
      'Removed profile';

  List<String> plainOf(String id) => _plain[id] ?? const [];

  BrowserProfiles withPlain(String id, String host) =>
      has(id) ? _with(plain: _plainOf(id, [...plainOf(id), host])) : this;

  BrowserProfiles withoutPlain(String id, String host) =>
      _with(plain: _plainOf(id, plainOf(id).where((other) => other != host)));

  Map<String, List<String>> _plainOf(String id, Iterable<String> hosts) => {
    ..._plain,
    id: _latest(hosts),
  };

  BrowserProfiles withNew() {
    if (full) return this;
    final taken = {for (final profile in all) profile.name};
    var name = 'New profile';
    for (var number = 2; taken.contains(name); number++) {
      name = 'New profile $number';
    }
    return _with(own: [...own, BrowserProfile(randomUuid(), name)]);
  }

  BrowserProfiles renamed(String id, String text) {
    final name = _nameOf(text);
    if (name.isEmpty) return this;
    return _with(
      own: [
        for (final profile in own)
          profile.id == id ? BrowserProfile(id, name) : profile,
      ],
    );
  }

  BrowserProfiles startingWith(String id) => _with(start: id);

  BrowserProfiles without(String id) => _with(
    own: [
      for (final profile in own)
        if (profile.id != id) profile,
    ],
    leaving: [...leaving, id],
    plain: {..._plain}..remove(id),
  );

  BrowserProfiles gone(String id) => _with(
    leaving: [
      for (final other in leaving)
        if (other != id) other,
    ],
  );

  BrowserProfiles _with({
    List<BrowserProfile>? own,
    String? start,
    List<String>? leaving,
    Map<String, List<String>>? plain,
  }) => BrowserProfiles(
    own: own ?? this.own,
    start: start ?? _start,
    leaving: leaving ?? this.leaving,
    plain: plain ?? _plain,
  );

  Map<String, Object?> toJson() => {
    'own': [
      for (final BrowserProfile(:id, :name) in own) {'id': id, 'name': name},
    ],
    'start': _start,
    'leaving': leaving,
    'plain': {..._plain}..remove(BrowserProfile.incognito.id),
  };
}

typedef BrowserAllowed = ({String profile, String host});

abstract final class BrowserProfileData() {
  static const _native = MethodChannel('liquid/browser');
  static final _allowed = StreamController<BrowserAllowed>.broadcast(
    sync: true,
  );

  static Stream<BrowserAllowed> get allowed => _allowed.stream;

  static void allow(BrowserAllowed told) => _allowed.add(told);

  static void tell(BrowserProfiles profiles) {
    for (final id in profiles.leaving) {
      _native.invokeMethod<void>('sites', {
        'profile': id,
        'hosts': const <String>[],
      }).ignore();
    }
    for (final BrowserProfile(:id, :name) in profiles.all) {
      _native.invokeMethod<void>('sites', {
        'profile': id,
        if (id != BrowserProfile.incognito.id) 'name': name,
        'hosts': profiles.plainOf(id),
      }).ignore();
    }
  }

  static Future<void> clear(String profile) =>
      _native.invokeMethod('clearProfile', {'profile': profile});

  static Future<bool> delete(String profile) async {
    try {
      await _native.invokeMethod<void>('deleteProfile', {'profile': profile});
      return true;
    } on PlatformException {
      return false;
    }
  }

  static Future<void> start(
    BrowserProfiles saved,
    ValueChanged<String> gone,
  ) async {
    try {
      BrowserProfiles.supported.value =
          await _native.invokeMethod<bool>('hasProfiles') ?? false;
    } on MissingPluginException {
      BrowserProfiles.supported.value = false;
    }
    tell(saved);
    for (final id in saved.leaving) {
      if (await delete(id)) gone(id);
    }
  }
}
