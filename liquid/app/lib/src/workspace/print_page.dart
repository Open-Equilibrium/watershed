import 'dart:collection';

import 'package:flutter/services.dart';
import 'package:intl/intl.dart';

import '../media_type.dart';
import '../rust/api/section.dart';
import '../rust/api/workspace.dart';
import 'calculation_block.dart' show calculationText;
import 'kept_read.dart';
import 'lookup.dart';
import 'page_views.dart';
import 'print_html.dart';
import 'print_pictures.dart';
import 'print_table.dart';
import 'table_rows.dart';
import 'section/section_links.dart';
import 'section/section_model.dart';
import 'workspace_state.dart';

class const PrintCancelled() implements Exception;

class PrintPage(
  final WorkspaceState state,
  final NumberFormat numbers,
  final String locale,
) {
  final html = PrintHtml();
  late final table = PrintTable(html, numbers, locale, progress);
  void Function(String)? progress;
  late PrintSettings _settings;
  final _rows = <(String, String)>{};
  StringBuffer get out => html.body;

  Future<String> render(
    String root,
    PrintSettings settings, {
    required bool subpages,
  }) => document(root, settings, subpages: subpages).join();

  Stream<String> document(
    String root,
    PrintSettings settings, {
    required bool subpages,
  }) async* {
    _settings = settings;
    final rootTitle = titled(state.titleOf(root));
    final pages = Queue<(String, BridgeRowPage?)>()
      ..add((root, state.rowPages[root]));
    final active = state.currentPage.value;
    final area = state.areaOfPage(root);
    final tree = subpages && area != null
        ? state.pages(area).value
        : const <BridgePage>[];
    while (pages.isNotEmpty) {
      final (id, row) = pages.removeFirst();
      if (!html.pages.add(id)) continue;
      final title = titled(row?.title ?? state.titleOf(id));
      progress?.call('Preparing “$title”…');
      final page = active != null && active.page == id && !active.closed
          ? active
          : PageViews(state, id);
      try {
        out.write(
          '<article id="p-${Uri.encodeComponent(id)}"><h1>${escaped(title)}</h1>',
        );
        if (row != null) await table.fields(state, row);
        var start = 0;
        while (true) {
          final read = await state.read(query(.views, page: id, start: start));
          for (final (index, view) in read.views.indexed) {
            progress?.call(
              'Preparing Block ${start + index + 1} of ${read.count}…',
            );
            try {
              await page.settle(view.block);
              await _block(page, view, subpages);
            } on TableChanged {
              rethrow;
            } on PrintCancelled {
              rethrow;
            } on Object {
              html.box(
                'Could not read ${view.kind.name} Block · ${titled(view.title)}',
              );
            }
          }
          start += read.views.length;
          if (start >= read.count) break;
          if (read.views.isEmpty) {
            throw StateError('The Page changed during export.');
          }
        }
        for (final child in tree) {
          if (child.parent == id && !child.template) {
            pages.add((child.id, null));
            out.write('<p>');
            html.internal(child.id, titled(child.title));
            out.write('</p>');
          }
        }
        for (final (block, row) in _rows) {
          final place = await state.rowPages.of(block, row);
          if (place != null && place.written && place.movedTo == null) {
            pages.add((place.page, place));
          }
        }
        _rows.clear();
        out.write('</article>');
      } finally {
        if (page != active) page.dispose();
      }
    }
    final font = await rootBundle.load('assets/fonts/liquid-serif-bold.ttf');
    progress?.call('Writing the print copy…');
    yield* html.finish(rootTitle, settings, Uint8List.sublistView(font));
  }

  Future<void> _block(PageViews page, BridgeView view, bool subpages) async {
    final block = view.block;
    final address = '$pageLink${page.page}/$block';
    final title = view.title;
    Future<BridgeAnswer> read(BridgeQueryKind kind) =>
        state.read(query(kind, page: page.page, block: block));
    if (title.isNotEmpty &&
        !const {
          BridgeBlockKind.app,
          BridgeBlockKind.embed,
          BridgeBlockKind.conversation,
        }.contains(view.kind)) {
      out.write('<h3>${escaped(title)}</h3>');
    }
    switch (view.kind) {
      case .section:
        final read = KeptRead(
          state.workspace.sectionReader(page: page.page, block: block),
          (part) => part.paragraphs,
        );
        try {
          final paras = (await read()).map(Para.of).toList();
          final numbers = SectionModel.outline(paras).numbers;
          for (final (i, para) in paras.indexed) {
            _paragraph(
              para.slice(0, para.text.length, workspace: state),
              numbers[i],
            );
          }
        } finally {
          read.dispose();
        }
      case .code:
        final code = await read(.code);
        await html.code(code.text ?? '', code.language);
      case .math:
        await html.math((await read(.math)).text ?? '');
      case .database:
        await table.write(
          page,
          view,
          subpages ? (table, row) => _rows.add((table, row)) : null,
        );
      case .chart:
        await html.chart((await read(.chart)).chart, numbers, locale);
      case .whiteboard:
        await html.board(page, view);
      case .calculation:
        final lines = (await read(.calculation)).lines;
        if (lines.isEmpty) html.box('Empty calculation');
        for (final line in lines) {
          out.write(
            '<p><b>${escaped(line.label)}</b>  ${escaped(calculationText(line, numbers))}</p>',
          );
        }
      case .media:
        final file = (await read(.media)).media;
        if (file == null) {
          html.box('File unavailable');
        } else if ({...pictureTypes, 'image/bmp'}.contains(file.mediaType)) {
          await html.photo(page, view, file, _settings, progress);
        } else if (file.mediaType.startsWith('video/')) {
          html.box('Video · ${file.name}', address);
        } else {
          html.box('File · ${file.name}');
        }
      case .app:
        html.box('App · ${titled(title)}', address);
      case .embed:
        final embed = (await read(.embed)).embed;
        html.box('Web embed · ${titled(embed?.name ?? title)}', embed?.address);
      case .conversation:
        html.box('Conversation · ${titled(title)} · Messages omitted');
      case .unknown:
        html.box('Unsupported Block · ${view.kindName ?? 'Unknown'}');
    }
  }

  void _paragraph(BridgeParagraph para, int number) {
    final (tag, prefix) = switch (para.style) {
      .heading1 => ('h2', ''),
      .heading2 => ('h3', ''),
      .heading3 => ('h4', ''),
      .quote => ('blockquote', ''),
      .numbered => ('p', '$number. '),
      .bullet => ('p', '• '),
      .todo => ('p', '☐ '),
      .done => ('p', '☑ '),
      .toggle || .folded => ('p', '▾ '),
      .paragraph => ('p', ''),
    };
    out.write('<$tag>${'    ' * para.indent}$prefix');
    if (para.callout case final callout?) {
      out.write('<b>${escaped(callout.kind.name)}</b>  ');
    }
    for (final run in para.runs) {
      final tags = <String>[];
      var text = run.text;
      String? url;
      for (final mark in run.marks) {
        switch (mark.kind) {
          case .added || .removed || .was:
            throw StateError('Only a version shows this mark.');
          case .bold:
            tags.add('strong');
          case .italic:
            tags.add('em');
          case .code:
            tags.add('code');
          case .strike:
            tags.add('s');
          case .link:
            url = mark.url;
          case .value || .mention:
            text = text.replaceAll(
              '\uFFFC',
              mark.shown ?? mark.problem ?? 'Unavailable',
            );
            if (mark.url case final ref? when ref.startsWith('page:')) {
              url = '$pageLink${ref.substring(5)}';
            }
        }
      }
      for (final tag in tags) {
        out.write('<$tag>');
      }
      if (url == null) {
        out.write(escaped(text));
      } else if (liquidReference(url) case final ref?) {
        html.internal(ref.page, text);
      } else {
        html.link(url, text);
      }
      for (final tag in tags.reversed) {
        out.write('</$tag>');
      }
    }
    out.write('</$tag>');
  }
}
