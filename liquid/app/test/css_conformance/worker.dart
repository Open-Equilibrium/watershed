import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

typedef Answer = Map<String, Object?>;

final class AppWorker {
  AppWorker._(this._process) {
    _process.stdout.listen(_received);
  }

  final Process _process;
  final _answers = <Completer<Answer>>[];
  final _held = BytesBuilder();

  static final _fonts = <String, Future<Uint8List>>{};

  static String _program() {
    final target = Platform.environment['CARGO_TARGET_DIR'] ?? '../../target';
    final program = File('$target/debug/liquid-app-worker');
    if (!program.existsSync()) {
      throw StateError(
        'build the App worker first: cargo build -p liquid-app-runtime '
        '--features worker,unconfined-for-tests',
      );
    }
    return program.absolute.path;
  }

  static Future<Process> _spawn([List<String> more = const []]) =>
      Process.start(_program(), [
        ...['--confinement', 'unconfined-for-tests'],
        ...more,
      ]);

  static Future<AppWorker> start() async => AppWorker._(await _spawn());

  static Future<Uint8List> font(String text) =>
      _fonts[text] ??= _rebuilt(base64Decode(text));

  static Future<Uint8List> _rebuilt(Uint8List font) async {
    final process = await _spawn(const ['--font']);
    process.stdin
      ..add(_size(font.length))
      ..add(font);
    await process.stdin.close();
    final held = await process.stdout.fold(
      BytesBuilder(),
      (held, part) => held..add(part),
    );
    final answer = held.takeBytes();
    final start = 4 + ByteData.sublistView(answer).getUint32(0) + 4;
    return Uint8List.sublistView(answer, start);
  }

  static Uint8List _size(int length) =>
      Uint8List.sublistView(ByteData(4)..setUint32(0, length));

  bool get idle => _answers.isEmpty;

  void stop() => _process.kill();

  Future<Answer> ask(Answer request) {
    final body = utf8.encode(jsonEncode(request));
    _process.stdin
      ..add(_size(body.length))
      ..add(body);
    final answer = Completer<Answer>();
    _answers.add(answer);
    return answer.future;
  }

  Future<Answer> render(String method, List<Object?> args) =>
      ask({'op': 'render', 'view': 1, 'method': method, 'args': args});

  void _received(List<int> bytes) {
    _held.add(bytes);
    var held = _held.takeBytes();
    while (held.length >= 4) {
      final end = 4 + ByteData.sublistView(held).getUint32(0);
      if (held.length < end) break;
      final text = utf8.decode(Uint8List.sublistView(held, 4, end));
      held = held.sublist(end);
      _answers.removeAt(0).complete(jsonDecode(text) as Answer);
    }
    _held.add(held);
  }
}
