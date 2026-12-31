const url = `http://127.0.0.1:${port}/`;
const content = 'BT /F 18 Tf 10 40 Td (Station) Tj ET';
const scan = '8100'.repeat(Math.ceil(4960 * 7016 / 8 / 128)) + '80>';
const stream = (s, fields = '') => `<< ${fields} /Length ${s.length} >>\nstream\n${s}\nendstream`;
const objects = [
  '<< /Type /Catalog /Pages 2 0 R /OpenAction 5 0 R >>',
  '<< /Type /Pages /Count 6 /Kids [3 0 R 7 0 R 10 0 R 14 0 R 15 0 R 16 0 R] >>',
  '<< /Type /Page /Parent 2 0 R /MediaBox [0 0 100 80] /Contents 4 0 R /Annots [6 0 R] ' +
    '/Resources << /Font << /F << /Type /Font /Subtype /Type1 /BaseFont /Helvetica >> >> >> >>',
  stream(content),
  `<< /S /JavaScript /JS (globalThis.ran=true;fetch\\('${url}'\\)) >>`,
  `<< /Type /Annot /Subtype /Link /Rect [5 5 40 40] /A << /S /URI /URI (${url}) >> >>`,
  '<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Contents 8 0 R /Resources << /XObject << /Im 9 0 R >> >> >>',
  stream('q 595 0 0 842 0 0 cm /Im Do Q'),
  stream(scan, '/Type /XObject /Subtype /Image /Width 4960 /Height 7016 /ColorSpace /DeviceGray ' +
    '/BitsPerComponent 1 /Filter [/ASCIIHexDecode /RunLengthDecode]'),
  '<< /Type /Page /Parent 2 0 R /MediaBox [0 0 100 80] /Contents 11 0 R >>',
  stream('/Missing Do'),
  stream('broken', '/Type /XObject /Subtype /Image /Width 200 /Height 100 /ColorSpace /DeviceRGB ' +
    '/BitsPerComponent 8 /Filter /DCTDecode'),
  stream('q 100 0 0 50 0 0 cm /Bad Do Q 5 5 40 30 re f'),
  ...Array(3).fill('<< /Type /Page /Parent 2 0 R /MediaBox [0 0 100 80] /Contents 13 0 R ' +
    '/Resources << /XObject << /Bad 12 0 R >> >> >>'),
];
let body = '%PDF-1.7\n', offsets = '0000000000 65535 f \n';
objects.forEach((value, i) => {
  offsets += String(body.length).padStart(10, '0') + ' 00000 n \n';
  body += `${i + 1} 0 obj\n${value}\nendobj\n`;
});
body += `xref\n0 ${objects.length + 1}\n${offsets}trailer\n<< /Size ${objects.length + 1} /Root 1 0 R >>\nstartxref\n${body.length}\n%%EOF`;
let sheet = 0;
const engine = startPdf({ bytes: new TextEncoder().encode(body) }, (m) => {
  if (m.type === 'part') report('part:' + m.path);
  else if (m.type === 'opened') engine.draw(0, 100, 80);
  else if (m.type === 'drawn' && sheet < 2 && fromBase64(m.pixels).some(x => x < 128)) {
    if (++sheet === 1) engine.draw(1, 200, 283);
    else engine.draw(2, 100, 80);
  } else if (sheet >= 2 && sheet < 6 && m.type === 'failed') {
    if (++sheet < 6) engine.draw(sheet, 100, 80);
    else engine.find('station');
  } else if (m.type === 'found' && m.incomplete && m.matches.length === 1) engine.select(0, [10, 43], [80, 43]);
  else if (m.type === 'selected' && m.text === 'Station' && !self.ran) engine.draw(0, 100, 80);
  else if (m.type === 'drawn' && sheet === 6 && fromBase64(m.pixels).some(x => x < 128)) report('read');
  else report('unexpected ' + m.type + ' on sheet ' + sheet);
});
