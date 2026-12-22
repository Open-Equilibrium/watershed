'use strict';
function sealPage(sources) {
  const policy = document.createElement('meta');
  policy.httpEquiv = 'Content-Security-Policy';
  policy.content = `script-src ${sources || "'none'"}`;
  document.head.append(policy);
}
