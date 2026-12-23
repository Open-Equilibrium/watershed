import { externalUrl } from '../../previews/external_url.js';
export function wordLink(href) {
  if (!href) return undefined;
  if (href.startsWith('#'))
    return href.length > 1 ? { kind: 'internal', bookmark: href.slice(1) } : undefined;
  const url = externalUrl(href);
  return url ? { kind: 'external', url } : undefined;
}
