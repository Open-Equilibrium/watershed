import 'css/css_value.dart';

final class AppTree() {
  Json _last = const {};
  List<Object?> _styles = const [];
  Object? _turn;

  Json take(Json given) {
    final css = given['css']! as Json;
    final more = css['styles']! as List<Object?>;
    if (given['since'] == null) {
      _styles = more;
    } else {
      if (given['since'] != _turn) {
        throw StateError('an App sent a change of something else');
      }
      css['styles'] = _styles..addAll(more);
      if (given['pictures'] == true) {
        css['pictures'] = (_last['css']! as Json)['pictures'];
      }
      given = switch (given['root']) {
        final Json root => _node(_last, root),
        _ => {..._last},
      }..addAll({'css': css, 'sent': given['sent']});
    }
    _turn = given['sent'];
    return _last = given;
  }

  static Json _node(Json old, Json node) {
    final children = node['children'];
    if (children is! List<Object?>) return node;
    final before = (old['children'] as List<Object?>?) ?? const [];
    final made = <Object?>[];
    for (final child in children) {
      switch (child) {
        case {'same': [final int from, final int count]}:
          made.addAll(before.getRange(from, from + count));
        case {'same': [final int from, final int at, final Object word]}
            when word is String || word is num:
          final row = before[from]! as Json;
          final words = List.of(row['children']! as List<Object?>)..[at] = word;
          made.add({...row, 'children': words});
        case {'from': final int from}:
          made.add(
            _node(before[from]! as Json, (child as Json)..remove('from')),
          );
        default:
          made.add(child);
      }
    }
    return node..['children'] = made;
  }
}
