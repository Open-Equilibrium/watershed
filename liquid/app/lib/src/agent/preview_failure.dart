const previewFailed = 'Could not preview this file.';

String previewFailure(String code) => _failures[code] ?? previewFailed;

Object previewProblem(Object error) => _failures[error] ?? error;

const _failures = {
  'preview-failed': previewFailed,
  'preview-too-slow':
      'This file took too long to preview. Close it and try again.',
  'database-too-many-tables': 'Database previews are limited to 100 tables.',
  'database-table-missing': 'This table is unavailable.',
  'preview-too-large': 'This file has too much content to preview.',
  'image-too-large':
      'Image previews are limited to 32 megapixels and 16,384 pixels per side.',
  'file-load-failed': 'The file could not be loaded. Close it and try again.',
  'archive-too-many-entries': 'This archive contains more than 2,048 entries.',
  'archive-path-too-long': 'An archive path is too long to preview.',
  'archive-names-too-long':
      'The names in this archive are too long together to preview.',
  'picture-unreadable': 'This picture is damaged or too large to preview.',
  'archive-expanded-too-large':
      'The expanded archive exceeds the preview size or compression ratio '
      'limit.',
  'archive-entry-compression':
      'This file uses a compression that cannot be previewed.',
  'archive-entry-damaged': 'An archive entry is too large or damaged.',
  'archive-metadata-too-large': 'Archive metadata is too large.',
  'archive-empty': 'This archive has no readable entries.',
  'archive-entry-too-large': 'Entry previews are limited to 10 MB.',
  'encryption-unsupported':
      'This file uses encryption that the preview cannot open.',
  'zip-unreadable': 'This is not a readable ZIP archive.',
  'zip64-unsupported': 'Unsupported ZIP64 directory.',
  'zip64-damaged': 'This ZIP64 directory is too large or damaged.',
  'zip-directory-damaged': 'This ZIP directory is damaged.',
  'tar-numeric-format': 'This TAR uses an unsupported numeric format.',
  'tar-header-damaged': 'The TAR header is damaged.',
  'tar-metadata-damaged': 'The TAR metadata is damaged.',
  'disk-image-damaged': 'This disk image is damaged.',
  'disk-image-unsupported': 'Previews support disk images with an HFS+ volume.',
  'disk-image-apfs':
      'This disk image uses APFS, which cannot be previewed yet.',
  'disk-image-encrypted': 'This disk image is encrypted.',
  'disk-image-too-large':
      'Listing this disk image needs more than 128 MB of data.',
  'disk-image-too-many-entries':
      'This disk image contains more than 100,000 entries.',
  'disk-image-compression-unsupported':
      'This disk image uses a compression format that cannot be previewed. '
      'Zlib and ADC images are supported.',
  'disk-image-entry-compressed':
      'This file is stored compressed and cannot be previewed.',
  'epub-no-package': 'This EPUB has no readable package.',
  'epub-chapter-count':
      'This EPUB has no chapters or too many chapters to preview.',
  'epub-no-chapters': 'This EPUB has no readable chapters or image pages.',
  'epub-drm': 'This ebook requires a reader that supports its DRM.',
  'xml-invalid': 'This document contains invalid or unsupported XML.',
  'xml-too-much-content': 'This document has too much content to preview.',
  'xml-too-deep': 'This document is nested too deeply to preview.',
  'document-too-large': 'This file is too large to preview.',
  'parse-failed': 'Could not parse this file.',
  'office-too-many-entries':
      'This file contains too many archive entries to preview.',
  'office-too-large-expanded':
      'The expanded document is too large to preview safely.',
  'office-decryption-limit':
      'This document requires too much work to decrypt in the preview.',
  'office-invalid': 'This file is damaged or is not a valid Office document.',
  'rendered-too-large': 'The rendered document is too large to preview.',
  'repeated-content-invalid':
      'This document contains invalid repeated content.',
  'odf-no-content': 'This OpenDocument file has no readable content.',
  'odf-page-count': 'This document has no pages or too many pages to preview.',
  'ods-sheet-count':
      'This workbook has no sheets or too many sheets to preview.',
  'ods-cell-too-large': 'A spreadsheet cell is too large to preview.',
  'ods-too-much-text': 'This spreadsheet has too much text to preview.',
  'rtf-invalid': 'This is not a valid rich text document.',
  'rtf-too-many-pages': 'Rich text preview limited to 500 pages.',
  'rtf-too-much-content':
      'This rich text document has too much content to preview.',
  'rtf-too-deep': 'This rich text document is nested too deeply.',
  'rtf-damaged': 'This rich text document is damaged.',
  'rtf-byte-escape': 'Invalid rich text byte escape.',
  'rtf-binary-data': 'Invalid rich text binary data.',
  'rtf-code-page': 'This rich text code page is not supported.',
  'office-engine-stopped': 'The Office engine stopped.',
  'office-engine-unreadable': 'The Office engine sent an unreadable reply.',
  'office-not-open-xml': 'This is not a valid Office Open XML file.',
  'office-render': 'Could not render this Office document.',
  'office-timeout':
      'This document took too long to preview. Open it in another app.',
  'office-viewer-missing': 'Could not load the Office viewer.',
  'office-xml-declarations':
      'This document contains unsupported XML declarations.',
  'presentation-no-worker-fonts': 'This system cannot draw slides.',
  'presentation-slides':
      'Preview limited to presentations with 1 to 500 slides.',
  'workbook-cell-coordinates':
      'This workbook contains invalid cell coordinates.',
  'workbook-cell-metadata': 'This workbook contains invalid cell metadata.',
  'workbook-dimensions': 'This workbook contains invalid worksheet dimensions.',
  'workbook-duplicate-styles':
      'This workbook contains duplicate stylesheet blocks.',
  'workbook-inconsistent-rows':
      'This workbook contains inconsistent cell rows.',
  'workbook-missing-sheet': 'This workbook has a missing worksheet.',
  'workbook-no-data': 'This workbook has no worksheet data.',
  'workbook-no-visible-sheets': 'This workbook has no visible sheets.',
  'workbook-row-coordinates': 'This workbook contains invalid row coordinates.',
  'workbook-sheet-count': 'This workbook has invalid or too many sheets.',
  'workbook-structure': 'This workbook contains invalid worksheet structure.',
  'workbook-too-many-cells': 'This workbook exceeds the preview limit: 2 million cells or 8 million grid positions.',
  'workbook-too-many-rows':
      'This workbook exceeds the preview limit: 250,000 rows.',
  'workbook-xml-nesting': 'This workbook contains excessive XML nesting.',
  'word-fonts-unprepared': 'The document\'s fonts could not be prepared.',
  'word-limited-aliased-part':
      'Preview limited: this Word document has an aliased document part.',
  'word-limited-archive-paths':
      'Preview limited: this Word document has unsupported archive paths.',
  'word-limited-auxiliary-markup':
      'Preview limited: this Word document has too much auxiliary markup.',
  'word-limited-expanded-markup':
      'Preview limited: this Word document has too much expanded markup.',
  'word-limited-relationship': 'Preview limited: this Word document has an unsupported document relationship.',
  'word-limited-section-markup':
      'Preview limited: this Word document has too much section markup.',
  'word-limited-xml-nesting':
      'Preview limited: this Word document has excessive XML nesting.',
  'word-no-body': 'This Word document has no readable body.',
  'word-no-pages': 'The document produced no pages.',
  'word-section-markup': 'This Word document has too much section markup.',
  'word-too-many-pages': 'Preview limited to 1,000 pages.',
  'word-xml-nesting': 'This Word document has excessive XML nesting.',
};
