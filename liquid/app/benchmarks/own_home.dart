import 'dart:ffi';
import 'dart:io';

import 'package:ffi/ffi.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/replica.dart';

const _noKeychain = -25307;
const _passphrase = 'throwaway';

typedef _Texts = Int32 Function(Pointer<Utf8>, Pointer<Utf8>, Int32);
typedef _Create = Int32 Function(
  Pointer<Utf8>,
  Uint32,
  Pointer<Utf8>,
  Uint8,
  Pointer<Void>,
  Pointer<Pointer<Void>>,
);

late Directory _home;

void useOwnHome() {
  setUpAll(() => _home = _made());
  tearDownAll(() => _home.deleteSync(recursive: true));
}

Future<LiquidWorkspace> openInOwnHome() => LiquidWorkspace.open(
  dir: _home.createTempSync('workspace-').path,
  weekBegins: 0,
  create: true,
);

Directory _made() {
  final home = Directory('/tmp').createTempSync('liquid-');
  for (final folder in ['Keychains', 'Preferences']) {
    Directory('${home.path}/Library/$folder').createSync(recursive: true);
  }
  final setenv = DynamicLibrary.process()
      .lookupFunction<_Texts, int Function(Pointer<Utf8>, Pointer<Utf8>, int)>(
        'setenv',
      );
  using((arena) {
    for (final name in ['HOME', 'CFFIXED_USER_HOME']) {
      setenv(
        name.toNativeUtf8(allocator: arena),
        home.path.toNativeUtf8(allocator: arena),
        1,
      );
    }
  });
  if (Platform.isMacOS) _ownKeychain('${home.path}/Library/Keychains/own');
  return home;
}

void _ownKeychain(String path) => using((arena) {
  final security = DynamicLibrary.open(
    '/System/Library/Frameworks/Security.framework/Security',
  );
  final askNobody = security
      .lookupFunction<Int32 Function(Uint8), int Function(int)>(
        'SecKeychainSetUserInteractionAllowed',
      );
  final chosen = security
      .lookupFunction<
        Int32 Function(Pointer<Pointer<Void>>),
        int Function(Pointer<Pointer<Void>>)
      >('SecKeychainCopyDefault');
  final create = security
      .lookupFunction<
        _Create,
        int Function(
          Pointer<Utf8>,
          int,
          Pointer<Utf8>,
          int,
          Pointer<Void>,
          Pointer<Pointer<Void>>,
        )
      >('SecKeychainCreate');
  final choose = security
      .lookupFunction<
        Int32 Function(Pointer<Void>),
        int Function(Pointer<Void>)
      >('SecKeychainSetDefault');
  final keychain = arena<Pointer<Void>>();
  void done(String what, int status, [int wanted = 0]) {
    if (status != wanted) {
      throw StateError('This run could reach your keychain: $what $status');
    }
  }

  done('asking stays possible', askNobody(0));
  done('the home does not choose it', chosen(keychain), _noKeychain);
  final file = path.toNativeUtf8(allocator: arena);
  final phrase = _passphrase.toNativeUtf8(allocator: arena);
  done(
    'no own one was made',
    create(file, _passphrase.length, phrase, 0, nullptr, keychain),
  );
  done('the own one is not chosen', choose(keychain.value));
});
