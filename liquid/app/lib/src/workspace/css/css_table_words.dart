import 'css_box.dart';
import 'css_table.dart';
import 'css_words.dart';

bool _plain(Box table) =>
    table.tag != 'table' ||
    const {'none', 'presentation'}.contains(table.props['role']);

String? tableWords(Box box) {
  final grid = box.grid;
  if (grid == null || _plain(box) || grid.rows.isEmpty) return null;
  String count(int many, String one) => '$many $one${many == 1 ? '' : 's'}';
  final size =
      '${count(grid.rows.length, 'row')}, ${count(grid.across, 'column')}';
  return [?box.word('aria-label'), 'table', size].join(', ');
}

GridCell? cellOf(Box? box) {
  for (var up = box; up != null; up = up.parent) {
    if (up.cell case final cell?) return cell;
  }
  return null;
}

String? columnWords(GridCell? cell) {
  if (cell == null) return null;
  if (cell.box.tag != 'td' || _plain(cell.grid.table)) return null;
  final heads = <Box>{};
  for (var row = cell.row - 1; row >= 0; row--) {
    final over = cell.grid.slots[(row, cell.column)];
    if (over != null && _heads(over)) {
      heads.add(over.box);
    } else if (heads.isNotEmpty) {
      break;
    }
  }
  final words = [
    for (final head in heads.toList().reversed)
      head.word('abbr') ?? head.word('aria-label') ?? wordsOf(head),
  ].where((word) => word.isNotEmpty);
  return words.isEmpty ? null : words.join(', ');
}

bool _heads(GridCell cell) {
  if (cell.box.tag != 'th') return false;
  if (cell.box.word('scope') case final scope?) return scope.startsWith('col');
  return cell.box.parent!.children.every((other) => other.tag != 'td');
}
