const engine = startOffice({ bytes, name: 'a.docx', kind: 'docx', look: { dark: false } }, (message) =>
  report(message.type + ':' + (message.path ?? message.count ?? message.code)));
