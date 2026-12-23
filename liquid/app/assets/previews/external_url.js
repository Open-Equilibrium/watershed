'use strict';
const EXTERNAL_SCHEMES = new Set(['http:', 'https:', 'mailto:']);

function externalUrl(href) {
  try {
    const url = new URL(href);
    return EXTERNAL_SCHEMES.has(url.protocol) ? url.href : undefined;
  } catch {
    return undefined;
  }
}
