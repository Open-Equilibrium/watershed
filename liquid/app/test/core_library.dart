import 'dart:async';
import 'dart:convert';
import 'dart:ffi';
import 'dart:io';

import 'package:flutter_rust_bridge/flutter_rust_bridge_for_generated_io.dart';
import 'package:flutter_rust_bridge/src/generalized_frb_rust_binding/generalized_frb_rust_binding.dart';
import 'package:flutter_rust_bridge/src/main_components/port_manager.dart';
import 'package:liquid/src/rust/api/diff_lines.dart';
import 'package:liquid/src/rust/api/events.dart';
import 'package:liquid/src/rust/api/media.dart';
import 'package:liquid/src/rust/api/reader.dart';
import 'package:liquid/src/rust/api/replica.dart';
import 'package:liquid/src/rust/api/session.dart';
import 'package:liquid/src/rust/api/source.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/rust/frb_generated.dart';
import 'package:liquid/src/workspace/workspace_state.dart' as requests;

const _asset = 'package:liquid/src/rust/frb_generated.io.dart';
const _answerWithin = Duration(seconds: 30);
const _streamClosed = 2;

@Native<Int64 Function()>(symbol: 'liquid_test_port', assetId: _asset)
external int _newPort();

@Native<Pointer<Uint8> Function(Int64, Uint64)>(
  symbol: 'liquid_test_take',
  assetId: _asset,
)
external Pointer<Uint8> _take(int port, int millis);

@Native<Int64 Function()>(symbol: 'liquid_test_arrived', assetId: _asset)
external int _arrived();

@Native<Void Function(Pointer<Uint8>)>(
  symbol: 'liquid_test_free',
  assetId: _asset,
)
external void _free(Pointer<Uint8> parcel);

@Native<Size Function(Int64, Pointer<Uint8>, Size, Pointer<Uint8>, Bool)>(
  symbol: 'liquid_test_open',
  assetId: _asset,
  isLeaf: true,
)
external int _open(
  int port,
  Pointer<Uint8> folder,
  int length,
  Pointer<Uint8> key,
  bool create,
);

@Native<Void Function(Pointer<Uint8>, Size, Pointer<Uint8>, Bool)>(
  symbol: 'liquid_test_saved_by_another',
  assetId: _asset,
  isLeaf: true,
)
external void _savedByAnother(
  Pointer<Uint8> folder,
  int length,
  Pointer<Uint8> key,
  bool newer,
);

@Native<Void Function(Int64, Pointer<Uint8>, Size)>(
  symbol: 'liquid_test_ask',
  assetId: _asset,
  isLeaf: true,
)
external void _ask(int port, Pointer<Uint8> asked, int length);

@Native<Void Function(Int64, Pointer<Uint8>, Size)>(
  symbol: 'liquid_test_stage',
  assetId: _asset,
  isLeaf: true,
)
external void _stage(int port, Pointer<Uint8> asked, int length);

@Native<Size Function(Int64)>(symbol: 'liquid_test_session', assetId: _asset)
external int _session(int port);

@Native<Void Function(Uint64)>(symbol: 'liquid_test_passed', assetId: _asset)
external void _setPassed(int millis);

Uint8List? _receive(int port, [Duration patience = .zero]) {
  final parcel = _take(port, patience.inMilliseconds);
  if (parcel == nullptr) return null;
  final length = parcel.cast<Uint64>().value;
  final bytes = Uint8List.fromList((parcel + 8).asTypedList(length));
  _free(parcel);
  return bytes;
}

abstract interface class CoreCalls() {
  Future<T> through<T>(
    String name,
    Map<String, dynamic> args,
    T Function() run,
  );

  void begins(String name, Map<String, dynamic> args);

  Completer<void>? get uploadGate;
}

class CoreLibrary._() {
  static final instance = CoreLibrary._().._load();

  final _calls = Expando<CoreCalls>();
  final _ports = Expando<int>();
  final _readers =
      Expando<({CoreCalls? calls, String name, Map<String, dynamic> args})>();
  final _awaited = <int, void Function(Uint8List)>{};
  final _streams = <int, void Function(Uint8List)>{};
  RustStreamSink<dynamic>? _sink;
  bool _direct = false;
  late dynamic _answer;

  Uint8List keychain = Uint8List(32);
  final weeksBegun = <int>[];

  late final _Api _api;

  void _load() {
    try {
      _newPort();
    } on ArgumentError catch (error) {
      throw StateError(
        'This run has no Rust library with the test entry. `flutter test` in '
        'liquid/app builds it through hook/build.dart: $error',
      );
    }
    final library = ExternalLibrary.open(
      File(
        Platform.isMacOS
            ? 'build/native_assets/macos/libliquid_bridge.dylib'
            : 'build/native_assets/linux/libliquid_bridge.so',
      ).absolute.path,
    );
    final binding = GeneralizedFrbRustBinding(library);
    final handler = _Handler(this);
    _api = _Api(
      this,
      handler: handler,
      wire: .fromExternalLibrary(library),
      generalizedFrbRustBinding: binding,
      portManager: PortManager(binding, handler),
    );
    RustLib.initMock(api: _api);
  }

  void saveByAnotherLiquid(String folder, {required bool newer}) {
    final path = utf8.encode(folder);
    _savedByAnother(path.address, path.length, keychain.address, newer);
  }

  BridgeCleanup? deleteOlder(String folder, [BridgeCleanup? removed]) {
    final reply = _askOn(_newPort(), {
      'delete': folder,
      'key': keychain,
      'removed': removed?.workspace,
      'store': removed?.store,
    });
    if (reply == null) return null;
    final [workspace, store] = reply as List;
    return BridgeCleanup(
      workspace: workspace as String,
      store: store as String?,
    );
  }

  LiquidWorkspace open(
    String folder,
    Uint8List key, {
    bool create = true,
    CoreCalls? calls,
    Map<String, Object?>? model,
  }) {
    final port = _newPort();
    if (model != null) _askOn(port, {'model': model});
    final path = utf8.encode(folder);
    final opened = _open(port, path.address, path.length, key.address, create);
    if (opened == 0) throw _api.unopened(_receive(port)!);
    final workspace = LiquidWorkspaceImpl.frbInternalSseDecode(
      .from(opened),
      0,
    );
    _calls[workspace] = calls;
    _ports[workspace] = port;
    return workspace;
  }

  LiquidWorkspace window(LiquidWorkspace workspace) =>
      LiquidWorkspaceImpl.frbInternalSseDecode(
        .from(ask(workspace, {'window': true})! as int),
        0,
      );

  Object? ask(LiquidWorkspace workspace, Map<String, Object?> asked) =>
      _askOn(_ports[workspace]!, asked);

  ({BridgeDiffLines lines, BridgeDiffLines withoutSpaces}) linesOf(
    String patch,
  ) {
    final [lines, withoutSpaces] = _askOn(_newPort(), {'lines': patch}) as List;
    return (lines: _packed(lines), withoutSpaces: _packed(withoutSpaces));
  }

  BridgeDiffLines _packed(Object? answer) {
    final [text, ends, before, after, widest, columns] = answer! as List;
    Uint32List numbers(Object? list) => .fromList((list! as List).cast());
    return .new(
      text: text,
      ends: numbers(ends),
      before: numbers(before),
      after: numbers(after),
      widest: numbers(widest),
      columns: columns,
    );
  }

  Object? _askOn(int port, Map<String, Object?> asked) {
    final request = utf8.encode(jsonEncode(asked));
    _ask(port, request.address, request.length);
    return _answered(port);
  }

  Object? _answered(int port) {
    final answer = jsonDecode(utf8.decode(_receive(port)!)) as Map;
    deliver();
    if (answer['error'] case final String error) throw StateError(error);
    return answer['answer'];
  }

  int newStage() => _newPort();

  Object? stage(int port, Map<String, Object?> asked) {
    final request = utf8.encode(jsonEncode(asked));
    _stage(port, request.address, request.length);
    return _answered(port);
  }

  AgentSession session(int stage) {
    final opened = _session(stage);
    if (opened == 0) throw StateError(utf8.decode(_receive(stage)!));
    return AgentSessionImpl.frbInternalSseDecode(.from(opened), 0);
  }

  Duration _passed = .zero;

  void pass(Duration time) => _setPassed((_passed += time).inMilliseconds);

  void startClock() => pass(-_passed);

  T now<T>(Future<T> Function() ask) {
    final before = _direct;
    _direct = true;
    try {
      ask().ignore();
      return switch (_answer) {
        (error: final Object error) => throw error,
        final answer => answer as T,
      };
    } finally {
      _direct = before;
    }
  }

  S _run<S, E extends Object>(NormalTask<S, E> task) {
    final port = _newPort();
    task.callFfi(port);
    final bytes = _receive(port, _answerWithin);
    if (bytes == null) {
      throw TimeoutException('${task.constMeta.debugName} gave no answer');
    }
    if (_sink == null) deliver();
    return task.codec.decodeObject(bytes);
  }

  Future<S> _later<S, E extends Object>(NormalTask<S, E> task) {
    final (port, answer) = (_newPort(), Completer<S>());
    _awaited[port] = (bytes) =>
        answer.complete(Future.sync(() => task.codec.decodeObject(bytes)));
    task.callFfi(port);
    return answer.future;
  }

  void deliver() {
    for (final port in [..._awaited.keys]) {
      if (_receive(port) case final got?) _awaited.remove(port)!(got);
    }
    for (var port = _arrived(); port != 0; port = _arrived()) {
      final got = _receive(port)!;
      _streams[port]?.call(got);
    }
  }

  Future<S> _execute<S, E extends Object>(NormalTask<S, E> task) {
    final (:calls, :name, :args) = switch (task.argValues.firstOrNull) {
      final BridgeReader reader => _readers[reader]!,
      final LiquidWorkspace workspace => (
        calls: _calls[workspace],
        name: task.constMeta.debugName,
        args: task.argMap,
      ),
      _ => (calls: null, name: '', args: const <String, dynamic>{}),
    };
    if (task.argValues.lastOrNull case final RustStreamSink<dynamic> sink) {
      _sink = sink;
      calls?.begins(name, args);
      return Future.sync(() => _run(task));
    }
    if (task.argValues.firstOrNull is AgentSession) return _later(task);
    if (_direct) {
      try {
        _answer = _run(task);
      } on Object catch (error) {
        _answer = (error: error);
      }
      return Completer<S>().future;
    }
    return calls == null
        ? Future.sync(() => _run(task))
        : calls.through(name, args, () => _run(task));
  }

  BridgeReader _reader(
    LiquidWorkspace workspace,
    BridgeReader reader, {
    required String name,
    Map<String, dynamic> args = const {},
  }) {
    _readers[reader] = (
      calls: _calls[workspace],
      name: 'LiquidWorkspace_$name',
      args: args,
    );
    return reader;
  }

  Stream<T> _stream<T>(
    SseCodec<T, AnyhowException> codec,
    Stream<T> Function() start, {
    bool begins = false,
  }) {
    final controller = StreamController<T>();
    start();
    final port = int.parse(_sink!.setupAndSerialize(codec: codec));
    _sink = null;
    void feed(Uint8List bytes) {
      if (bytes.first == _streamClosed) {
        _streams.remove(port);
        controller.close().ignore();
      } else {
        controller.add(codec.decodeObject(bytes));
      }
    }

    _streams[port] = feed;
    if (begins) feed(_receive(port, _answerWithin)!);
    deliver();
    return controller.stream;
  }
}

extension on CoreLibrary {
  Iterable<T> _whole<T>(
    SseCodec<T, AnyhowException> codec,
    Stream<T> Function() start,
  ) {
    start();
    final port = int.parse(_sink!.setupAndSerialize(codec: codec));
    _sink = null;
    final sent = <Uint8List>[];
    do {
      sent.add(_receive(port, _answerWithin)!);
    } while (sent.last.first != _streamClosed);
    return sent.take(sent.length - 1).map(codec.decodeObject);
  }

  Stream<BridgeUpload> _upload(
    LiquidWorkspace workspace,
    SseCodec<BridgeUpload, AnyhowException> codec,
    Stream<BridgeUpload> Function() start,
  ) async* {
    for (final upload in _whole(codec, start)) {
      if (upload.written == upload.size) {
        await _calls[workspace]?.uploadGate?.future;
      }
      yield upload;
    }
  }
}

class _Handler(final CoreLibrary _core) extends BaseHandler {
  @override
  Future<S> executeNormal<S, E extends Object>(NormalTask<S, E> task) =>
      _core._execute(task);
}

class _Api(
  final CoreLibrary _core, {
  required super.handler,
  required super.wire,
  required super.generalizedFrbRustBinding,
  required super.portManager,
}) extends RustLibApiImpl {
  SseCodec<T, AnyhowException> _codec<T>(
    T Function(SseDeserializer) decodeSuccessData,
  ) => SseCodec(
    decodeSuccessData: decodeSuccessData,
    decodeErrorData: sse_decode_AnyhowException,
  );

  BridgeUnopened unopened(Uint8List told) =>
      sse_decode_bridge_unopened(.new(told.buffer.asByteData()));

  @override
  Future<LiquidWorkspace> crateApiReplicaLiquidWorkspaceOpen({
    required String dir,
    required int weekBegins,
    required bool create,
  }) => Future.sync(() {
    final workspace = _core.open(dir, _core.keychain, create: create);
    _core.ask(workspace, {'week': weekBegins});
    _core.weeksBegun.add(weekBegins);
    return workspace;
  });

  @override
  Future<BridgeCleanup?> crateApiReplicaLiquidWorkspaceDeleteOlder({
    required String dir,
    BridgeCleanup? removed,
  }) async => _core.deleteOlder(dir, removed);

  @override
  Stream<BridgeChange> crateApiReplicaLiquidWorkspaceSubscribe({
    required LiquidWorkspace that,
    required int subscription,
    required BridgeResource resource,
  }) => _core._stream(
    _codec(sse_decode_bridge_change),
    () => super.crateApiReplicaLiquidWorkspaceSubscribe(
      that: that,
      subscription: subscription,
      resource: resource,
    ),
  );

  @override
  Stream<BridgeEvent> crateApiSessionAgentSessionEvents({
    required AgentSession that,
    required int id,
  }) => _core._stream(
    _codec(sse_decode_bridge_event),
    () => super.crateApiSessionAgentSessionEvents(that: that, id: id),
  );

  @override
  BridgeReader crateApiReplicaLiquidWorkspacePagesReader({
    required LiquidWorkspace that,
    required String area,
  }) => _core._reader(
    that,
    super.crateApiReplicaLiquidWorkspacePagesReader(that: that, area: area),
    name: 'query',
    args: {'query': requests.query(.pages, area: area)},
  );

  @override
  BridgeReader crateApiReplicaLiquidWorkspaceSectionReader({
    required LiquidWorkspace that,
    required String page,
    required String block,
  }) => _core._reader(
    that,
    super.crateApiReplicaLiquidWorkspaceSectionReader(
      that: that,
      page: page,
      block: block,
    ),
    name: 'query',
    args: {'query': requests.query(.section, page: page, block: block)},
  );

  @override
  BridgeReader crateApiReplicaLiquidWorkspacePendingReader({
    required LiquidWorkspace that,
  }) => _core._reader(
    that,
    super.crateApiReplicaLiquidWorkspacePendingReader(that: that),
    name: 'to_review',
  );

  @override
  Stream<BridgeListed> crateApiReplicaLiquidWorkspaceListedFiles({
    required LiquidWorkspace that,
    required String area,
    required List<BridgeListedFile> opened,
  }) => Stream.fromIterable(
    _core._whole(
      _codec(sse_decode_bridge_listed),
      () => super.crateApiReplicaLiquidWorkspaceListedFiles(
        that: that,
        area: area,
        opened: opened,
      ),
    ),
  );

  @override
  Stream<BridgeUpload> crateApiReplicaLiquidWorkspaceAddFile({
    required LiquidWorkspace that,
    required String path,
  }) => _core._upload(
    that,
    _codec(sse_decode_bridge_upload),
    () => super.crateApiReplicaLiquidWorkspaceAddFile(that: that, path: path),
  );

  @override
  Stream<BridgeAppView> crateApiReplicaLiquidWorkspaceOpenAppView({
    required LiquidWorkspace that,
    required int view,
    required String page,
    required String block,
    String? role,
  }) => _core._stream(
    _codec(sse_decode_bridge_app_view),
    begins: true,
    () => super.crateApiReplicaLiquidWorkspaceOpenAppView(
      that: that,
      view: view,
      page: page,
      block: block,
      role: role,
    ),
  );
}
