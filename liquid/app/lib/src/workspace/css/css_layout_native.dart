import 'dart:convert';
import 'dart:ffi';
import 'dart:typed_data';

import 'package:ffi/ffi.dart';

typedef Measure = (double, double, double) Function(
  int node,
  double knownWidth,
  double knownHeight,
  double width,
  double height,
  double basis,
);

const layoutFields = 17;
const minContent = -2.0;
const maxContent = -3.0;

const _library = 'package:liquid/src/rust/frb_generated.io.dart';

typedef _MeasureNative = Void Function(
  Uint32,
  Float,
  Float,
  Float,
  Float,
  Float,
  Pointer<Float>,
);

final class _Handle extends Opaque {}

@Native<Pointer<_Handle> Function(Pointer<Uint8>, Size)>(
  symbol: 'liquid_app_layout_new',
  assetId: _library,
)
external Pointer<_Handle> _new(Pointer<Uint8> json, int length);

@Native<Bool Function(Pointer<_Handle>, Uint32, Pointer<Uint8>, Size)>(
  symbol: 'liquid_app_layout_style',
  assetId: _library,
)
external bool _style(
  Pointer<_Handle> tree,
  int node,
  Pointer<Uint8> json,
  int length,
);

@Native<Bool Function(Pointer<_Handle>, Uint32)>(
  symbol: 'liquid_app_layout_dirty',
  assetId: _library,
)
external bool _dirty(Pointer<_Handle> tree, int node);

@Native<
  Bool Function(
    Pointer<_Handle>,
    Float,
    Float,
    Bool,
    Pointer<NativeFunction<_MeasureNative>>,
    Pointer<Float>,
    Size,
  )
>(symbol: 'liquid_app_layout_compute', assetId: _library)
external bool _compute(
  Pointer<_Handle> tree,
  double width,
  double height,
  bool fit,
  Pointer<NativeFunction<_MeasureNative>> measure,
  Pointer<Float> out,
  int length,
);

@Native<Void Function(Pointer<_Handle>)>(
  symbol: 'liquid_app_layout_free',
  assetId: _library,
)
external void _free(Pointer<_Handle> tree);

(Measure, void Function(Object, StackTrace))? _asked;

void _measure(
  int node,
  double knownWidth,
  double knownHeight,
  double width,
  double height,
  double basis,
  Pointer<Float> out,
) {
  final (measure, failed) = _asked!;
  try {
    final (made, tall, baseline) = measure(
      node,
      knownWidth,
      knownHeight,
      width,
      height,
      basis,
    );
    out[0] = made;
    out[1] = tall;
    out[2] = baseline;
  } on Object catch (error, stack) {
    failed(error, stack);
  }
}

final _callback = Pointer.fromFunction<_MeasureNative>(_measure);

final class LayoutTree implements Finalizable {
  LayoutTree(List<Object?> boxes) : _count = boxes.length {
    _handle = _encoded(boxes, _new);
    if (_handle == nullptr) {
      throw StateError('the App nests or holds too many boxes to lay out');
    }
    _finalizer.attach(this, _handle.cast(), detach: this);
  }

  static final _finalizer = NativeFinalizer(
    Native.addressOf<NativeFunction<Void Function(Pointer<_Handle>)>>(_free)
        .cast(),
  );

  final int _count;
  late final Pointer<_Handle> _handle;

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

  void style(int node, Map<String, Object?> style) => _changed(
    _encoded(style, (json, length) => _style(_handle, node, json, length)),
  );

  void dirty(int node) => _changed(_dirty(_handle, node));

  void _changed(bool done) {
    if (!done) throw StateError('the App layout refused a change');
  }

  Float32List compute(
    double width,
    double height,
    Measure measure, {
    bool fit = false,
  }) {
    final length = _count * layoutFields;
    final out = calloc<Float>(length);
    final outer = _asked;
    (Object, StackTrace)? failure;
    _asked = (measure, (error, stack) => failure ??= (error, stack));
    try {
      final done = _compute(
        _handle,
        width,
        height,
        fit,
        _callback,
        out,
        length,
      );
      if (failure case (final error, final stack)) {
        Error.throwWithStackTrace(error, stack);
      }
      if (!done) throw StateError('the App takes too much work to lay out');
      return Float32List.fromList(out.asTypedList(length));
    } finally {
      _asked = outer;
      calloc.free(out);
    }
  }
}
