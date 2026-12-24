import 'dart:ffi';
import 'dart:io';

import 'package:ffi/ffi.dart';

abstract interface class Families() {
  static final Families system = Platform.isMacOS ? _AppleFamilies() : _Any();

  bool holds(String family);
}

final class _Any() implements Families {
  @override
  bool holds(String family) => true;
}

typedef _Name = Pointer<Void> Function(Pointer<Utf8>);
typedef _Ask = Pointer<Void> Function(Pointer<Void>, Pointer<Void>);
typedef _AskOf = Pointer<Void> Function(
  Pointer<Void>,
  Pointer<Void>,
  Pointer<Void>,
);

final class _AppleFamilies() implements Families {
  final _system = DynamicLibrary.open(
    '/System/Library/Frameworks/AppKit.framework/AppKit',
  );

  late final _class = _system.lookupFunction<_Name, _Name>('objc_getClass');
  late final _name = _system.lookupFunction<_Name, _Name>('sel_registerName');
  late final _ask = _system.lookupFunction<_Ask, _Ask>('objc_msgSend');
  late final _askOf = _system.lookupFunction<_AskOf, _AskOf>('objc_msgSend');
  late final _push = _system
      .lookupFunction<Pointer<Void> Function(), Pointer<Void> Function()>(
        'objc_autoreleasePoolPush',
      );
  late final _pop = _system
      .lookupFunction<
        Void Function(Pointer<Void>),
        void Function(Pointer<Void>)
      >('objc_autoreleasePoolPop');

  @override
  bool holds(String family) => using((arena) {
    Pointer<Void> named(_Name find, String name) =>
        find(name.toNativeUtf8(allocator: arena));
    final pool = _push();
    final fonts = _ask(
      named(_class, 'NSFontManager'),
      named(_name, 'sharedFontManager'),
    );
    final text = _askOf(
      named(_class, 'NSString'),
      named(_name, 'stringWithUTF8String:'),
      family.toNativeUtf8(allocator: arena).cast(),
    );
    final members = text == nullptr
        ? nullptr
        : _askOf(fonts, named(_name, 'availableMembersOfFontFamily:'), text);
    _pop(pool);
    return members != nullptr;
  });
}
