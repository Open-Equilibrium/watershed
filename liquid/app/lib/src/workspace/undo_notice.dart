import '../format.dart' show plural;
import '../rust/api/history.dart';

String? undoNotice(BridgeLeft left) {
  final BridgeLeft(
    :cells,
    :texts,
    :blocks,
    :hidden,
    :views,
    :appViews,
    :purged,
  ) = left;
  final told = [
    if (cells == 1)
      '1 value was changed since and stays.'
    else if (cells > 1)
      '$cells values were changed since and stay.',
    if (texts > 0) 'Text that was rewritten since stays.',
    if (blocks == 1)
      'A Block stays, because others added to it.'
    else if (blocks > 1)
      '$blocks Blocks stay, because others added to them.',
    if (hidden > 0)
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
  ];
  return told.isEmpty ? null : told.join(' ');
}
