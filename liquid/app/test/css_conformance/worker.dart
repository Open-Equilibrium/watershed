import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

typedef Answer = Map<String, Object?>;

typedef AppFiles = ({Map<String, String> texts, Map<String, Uint8List> bytes});

typedef RebuiltFont = ({Answer facts, Uint8List bytes});

(int, int)? sizeOf(String name, Uint8List bytes) {
  if (!name.endsWith('.png')) return null;
  final size = ByteData.sublistView(bytes, 16, 24);
  return (size.getUint32(0), size.getUint32(4));
}

final class AppWorker._(final Process _process) {
  this {
    _process.stdout.listen(_received);
  }

  final _answers = <Completer<Answer>>[];
  final _held = BytesBuilder();

  static final _fonts = <Uint8List, Future<RebuiltFont>>{};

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
        '--confinement',
        Platform.isLinux ? 'seccomp' : 'unconfined-for-tests',
        ...more,
      ]);

  static Future<AppWorker> start() async => ._(await _spawn());

  static Future<RebuiltFont> font(Uint8List font) =>
      _fonts[font] ??= _rebuilt(font);

  static Future<RebuiltFont> _rebuilt(Uint8List font) async {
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
    final end = 4 + ByteData.sublistView(answer).getUint32(0);
    final verdict = utf8.decode(Uint8List.sublistView(answer, 4, end));
    final {'dropped': dropped, 'measures': measures} =
        jsonDecode(verdict) as Map<String, Object?>;
    final bytes = Uint8List.sublistView(answer, end + 4);
    final facts = {
      'bytes': bytes.length,
      'dropped': dropped,
      'measures': measures,
    };
    return (facts: facts, bytes: bytes);
  }

  static Uint8List _size(int length) =>
      .sublistView(ByteData(4)..setUint32(0, length));

  bool get idle => _answers.isEmpty;

  double get worked {
    final told = Process.runSync('ps', ['-otime=', '-p${_process.pid}']);
    final parts = '${told.stdout}'.trim().split(':').map(double.parse);
    return parts.fold(0, (sum, part) => sum * 60 + part);
  }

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

  Future<Answer> load(AppFiles files) async {
    final assets = <String, Answer>{};
    for (final MapEntry(key: name, value: bytes) in files.bytes.entries) {
      if (sizeOf(name, bytes) case (final width, final height)) {
        assets[name] = {
          'picture': {'width': width, 'height': height},
        };
      } else {
        assets[name] = {'font': (await font(bytes)).facts};
      }
    }
    return ask({
      'op': 'load',
      'entry': 'app.ts',
      'files': files.texts,
      'assets': assets,
    });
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
