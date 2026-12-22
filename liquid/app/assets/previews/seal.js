'use strict';
function sealPage(sources) {
  const policy = document.createElement('meta');
  policy.httpEquiv = 'Content-Security-Policy';
  policy.content = `script-src ${sources || "'none'"}`;
  document.head.append(policy);
}

const tellWithin = (most, post) => (message) => {
  let said = '';
  try {
    said = JSON.stringify(message);
  } catch {
    said = null;
  }
  post(said === null || said.length > most ? '{"type":"oversized"}' : said);
};
