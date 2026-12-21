import 'dart:convert';
import 'dart:ffi';
import 'dart:io';
import 'dart:typed_data';

import 'package:ffi/ffi.dart';

typedef Measure = (double, double, double) Function(
  int node,
  double knownWidth,
  double knownHeight,
  double width,
  double height,
);

const layoutFields = 15;
const minContent = -2.0;
const maxContent = -3.0;

typedef _MeasureNative = Void Function(
  Uint32,
  Float,
  Float,
  Float,
  Float,
  Pointer<Float>,
);

String? layoutLibraryPath;

final class _Engine {
  _Engine(DynamicLibrary library)
    : create = library
          .lookupFunction<
            Pointer<Void> Function(Pointer<Uint8>, Size),
            Pointer<Void> Function(Pointer<Uint8>, int)
          >('liquid_app_layout_new'),
      style = library
          .lookupFunction<
            Bool Function(Pointer<Void>, Uint32, Pointer<Uint8>, Size),
            bool Function(Pointer<Void>, int, Pointer<Uint8>, int)
          >('liquid_app_layout_style'),
      dirty = library
          .lookupFunction<
            Void Function(Pointer<Void>, Uint32),
            void Function(Pointer<Void>, int)
          >('liquid_app_layout_dirty'),
      compute = library
          .lookupFunction<
            Bool Function(
              Pointer<Void>,
              Uint32,
              Float,
              Float,
              Pointer<NativeFunction<_MeasureNative>>,
              Pointer<Float>,
              Size,
            ),
            bool Function(
              Pointer<Void>,
              int,
              double,
              double,
              Pointer<NativeFunction<_MeasureNative>>,
              Pointer<Float>,
              int,
            )
          >('liquid_app_layout_compute'),
      free = library.lookup('liquid_app_layout_free');

  factory _Engine.open() {
    final path =
        layoutLibraryPath ??
        (Platform.isMacOS
            ? '@executable_path/../Frameworks/liquid_bridge.framework/liquid_bridge'
            : 'libliquid_bridge.so');
    return _Engine(DynamicLibrary.open(path));
  }

  static final instance = _Engine.open();

  final Pointer<Void> Function(Pointer<Uint8>, int) create;
  final bool Function(Pointer<Void>, int, Pointer<Uint8>, int) style;
  final void Function(Pointer<Void>, int) dirty;
  final bool Function(
    Pointer<Void>,
    int,
    double,
    double,
    Pointer<NativeFunction<_MeasureNative>>,
    Pointer<Float>,
    int,
  )
  compute;
  final Pointer<NativeFunction<Void Function(Pointer<Void>)>> free;
}

Measure? _asked;

void _measure(
  int node,
  double knownWidth,
  double knownHeight,
  double width,
  double height,
  Pointer<Float> out,
) {
  final (made, tall, baseline) = _asked!(
    node,
    knownWidth,
    knownHeight,
    width,
    height,
  );
  out[0] = made;
  out[1] = tall;
  out[2] = baseline;
}

final _callback = Pointer.fromFunction<_MeasureNative>(_measure);

final class LayoutTree implements Finalizable {
  LayoutTree(List<Object?> nodes) : _count = nodes.length {
    _pointer = _encoded(nodes, _Engine.instance.create);
    if (_pointer == nullptr) throw StateError('the App layout is unreadable');
    _finalizer.attach(this, _pointer, detach: this);
  }

  static final _finalizer = NativeFinalizer(_Engine.instance.free);

  final int _count;
  late final Pointer<Void> _pointer;

  static T _encoded<T>(Object? value, T Function(Pointer<Uint8>, int) use) {
    final bytes = utf8.encode(jsonEncode(value));
    final memory = malloc<Uint8>(bytes.length);
    try {
      memory.asTypedList(bytes.length).setAll(0, bytes);
      return use(memory, bytes.length);
    } finally {
      malloc.free(memory);
    }
  }

  void style(int node, Map<String, Object?> style) => _encoded(
    style,
    (memory, length) => _Engine.instance.style(_pointer, node, memory, length),
  );

  void dirty(int node) => _Engine.instance.dirty(_pointer, node);

  Float32List compute(double width, double height, Measure measure) {
    final length = _count * layoutFields;
    final out = malloc<Float>(length);
    final outer = _asked;
    _asked = measure;
    try {
      _Engine.instance.compute(
        _pointer,
        0,
        width,
        height,
        _callback,
        out,
        length,
      );
      return Float32List.fromList(out.asTypedList(length));
    } finally {
      _asked = outer;
      malloc.free(out);
    }
  }
}
