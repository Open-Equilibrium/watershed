import '../rust/api/chart.dart';
import '../rust/api/replica.dart';

const _firstYear = 2000;
const _week = 7 * 24 * 60 * 60;
const _ahead = 57;

DateTime _at(int seconds) => .fromMillisecondsSinceEpoch(seconds * 1000);

int _seconds(DateTime at) => at.millisecondsSinceEpoch ~/ 1000;

int localOffset(int seconds) => _at(seconds).timeZoneOffset.inSeconds;

List<BridgeZoneOffset> zoneOffsets(
  DateTime now, [
  int Function(int seconds) offset = localOffset,
]) {
  final last = _seconds(now) + _ahead * _week;
  var from = _seconds(.utc(_firstYear));
  final found = [BridgeZoneOffset(from: from, seconds: offset(from))];
  while (from < last) {
    final until = from + _week;
    final after = offset(until);
    if (after != found.last.seconds) {
      var (before, changed) = (from, until);
      while (changed - before > 1) {
        final middle = (before + changed) ~/ 2;
        if (offset(middle) == found.last.seconds) {
          before = middle;
        } else {
          changed = middle;
        }
      }
      found.add(BridgeZoneOffset(from: changed, seconds: after));
    }
    from = until;
  }
  return found;
}

class HeldZone(final LiquidWorkspace _workspace) {
  Object? _known;
  Future<void> _set = Future.value();

  Future<void> hold() {
    final now = DateTime.now();
    final known = (
      now.year * 12 + now.month,
      now.timeZoneName,
      now.timeZoneOffset,
      DateTime(now.year).timeZoneOffset,
      DateTime(now.year, 7).timeZoneOffset,
    );
    if (known == _known) return _set;
    _known = known;
    return _set = _workspace.setZone(offsets: zoneOffsets(now)).onError((
      Object error,
      StackTrace trace,
    ) {
      _known = null;
      Error.throwWithStackTrace(error, trace);
    });
  }
}
