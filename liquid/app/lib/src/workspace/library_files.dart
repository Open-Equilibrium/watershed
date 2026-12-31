part of 'explorer.dart';

class const _Files({
  super.key,
  required final WorkspaceState state,
  required final String area,
  required final List<BridgeSource> sources,
  required final Widget Function(BridgeSource source, String inside) row,
}) extends StatefulWidget {
  @override
  State<_Files> createState() => _FilesState();
}

class _FilesState() extends State<_Files> {
  final _files = <BridgeListedFile>[];
  StreamSubscription<BridgeListed>? _reading;
  var _more = false;

  @override
  void initState() {
    super.initState();
    _reading = widget.state.workspace
        .listedFiles(area: widget.area, opened: widget.state.recentFiles)
        .listen(
          (part) => setState(() {
            _files.addAll(part.files);
            _more = part.more;
          }),
          onError: widget.state.readFailed,
          onDone: () => setState(() => _reading = null),
        );
  }

  @override
  void dispose() {
    unawaited(_reading?.cancel());
    super.dispose();
  }

  Widget _row(int index) {
    if (index == _files.length) {
      return _reading != null
          ? const LoadingRow()
          : _SourceRow(
              name: 'Only the first ${_files.length} files are listed',
              icon: LucideIcons.ellipsis,
              onOpen: null,
            );
    }
    final BridgeListedFile(source: id, path: inside) = _files[index];
    final source = widget.sources.byId(id);
    return source == null
        ? const SizedBox.shrink()
        : widget.row(source, inside);
  }

  @override
  Widget build(BuildContext context) => SliverFixedExtentList.builder(
    itemExtent: _twoLines,
    itemCount: _files.length + (_reading != null || _more ? 1 : 0),
    itemBuilder: (context, index) => _row(index),
  );
}
