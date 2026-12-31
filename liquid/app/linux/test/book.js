startReader({ bytes, name: 'Book', look: { dark: false } }, ({type}) => {
  if (type !== 'page') return;
  const inner = document.querySelector('iframe').contentDocument;
  if (!self.ran && !inner.querySelector('script, [onload], iframe') && inner.body.textContent.includes('Read')) report('clean');
  inner.querySelector('a').click();
});
