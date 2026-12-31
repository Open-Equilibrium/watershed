startDiagrams({}, ({ type, image, message }) => {
  report(type === 'drawn' && image?.startsWith('iVBOR') ? 'drawn' : String(message));
}).draw({
  source: 'flowchart LR\n A --> B', colors: { bg: '#ffffff', fg: '#000000' },
  room: 600, density: 2, font: 'serif', mono: 'monospace', large: false,
});
