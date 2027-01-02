import '../format.dart' show plural;
import '../rust/third_party/liquid_core.dart';
import '../rust/api/history.dart';

const _mostNamed = 20;

String? undoNotice(
  BridgeLeft left, {
  List<BridgeWent>? went,
  List<BridgeStays> stays = const [],
  bool listed = false,
  String? done = 'Reverted.',
}) {
  final BridgeLeft(:notices, :views, :appViews, :purged, :unnamed) = left;
  final (cells, texts, blocks, hidden) = listed
      ? (0, 0, 0, 0)
      : (left.cells, left.texts, left.blocks, left.hidden);
  final gone = went ?? const [];
  int leftOut(StaysWhy why) => stays
      .where((stay) => stay.why == why)
      .fold(0, (sum, stay) => sum + stay.count);
  final (moved, filled) = (leftOut(.moved), leftOut(.filled));
  final holding = leftOut(.addedTo) - left.blocks;
  final forGood = leftOut(.purged);
  final told = [
    if (went != null) ?done,
    ...notices,
    if (cells == 1)
      '1 value was changed since and stays.'
    else if (cells > 1)
      '$cells values were changed since and stay.',
    if (texts > 0) 'Text that was rewritten since stays.',
    if (blocks == 1)
      'A Block stays, because others added to it.'
    else if (blocks > 1)
      '$blocks Blocks stay, because others added to them.',
    if (moved > 0)
      '${plural(moved, 'change')} ${moved == 1 ? 'stays' : 'stay'}, because '
          'rows were moved or changed since.',
    if (holding > 0)
      '${plural(holding, 'change')} ${holding == 1 ? 'stays' : 'stay'}, because '
          'others added to what ${holding == 1 ? 'it' : 'they'} made.',
    if (filled > 0)
      '${plural(filled, 'import')} ${filled == 1 ? 'stays' : 'stay'}, because '
          'their new fields were filled since.',
    if (forGood > 0)
      '${plural(forGood, 'change')} ${forGood == 1 ? 'was' : 'were'} deleted '
          'for good and cannot be reverted.',
    if (gone.isNotEmpty)
      'Gone with it: ${[...gone.take(_mostNamed).map(_named), if (gone.length > _mostNamed) 'and ${gone.length - _mostNamed} more'].join('; ')}.'
    else if (hidden > 0)
      '${plural(hidden, 'change')} by others ${hidden == 1 ? 'is' : 'are'} '
          'hidden with it.',
    if (views == 1)
      'The View comes back when its Table is restored.'
    else if (views > 1)
      '$views Views come back when their Tables are restored.',
    if (appViews == 1)
      'The View comes back when its App is restored.'
    else if (appViews > 1)
      '$appViews Views come back when their Apps are restored.',
    if (purged == 1)
      '1 item was deleted for good and stays gone.'
    else if (purged > 1)
      '$purged items were deleted for good and stay gone.',
    if (unnamed) 'More may be gone than Liquid can name.',
  ];
  return told.isEmpty ? null : told.join(' ');
}

String _named(BridgeWent went) => [
  went.title,
  if (went.words case final words?) ': $words',
  if (went.byOthers) ' (by others)',
].join();
