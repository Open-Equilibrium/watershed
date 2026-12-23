'use strict';
const MAX_CUES = 4096;
const TTML_BLOCKS = new Set(['body', 'div', 'p']);
const UNIT_SECONDS = { h: 3600, min: 60, m: 60, s: 1, ms: 0.001 };

function mediaTime(value) {
  const time = value?.trim().replace(/^npt=/, '') ?? '';
  const clock = /^(?:(\d+):)?([0-5]?\d):([0-5]?\d(?:\.\d+)?)$/.exec(time);
  if (clock) return Number(clock[1] ?? 0) * 3600 + Number(clock[2]) * 60 + Number(clock[3]);
  const offset = /^(\d+(?:\.\d+)?)(h|min|m|s|ms)?$/.exec(time);
  return offset ? Number(offset[1]) * UNIT_SECONDS[offset[2] ?? 's'] : null;
}

const timePart = (href) => /#(?:[^#]*&)?(t=(?:npt:)?[\d:.]*(?:,[\d:.]+)?)(?:&|$)/.exec(href)?.[1] ?? null;

function vttTime(seconds) {
  const ms = Math.round(seconds * 1000);
  const two = (value) => String(value).padStart(2, '0');
  return `${two(Math.floor(ms / 3600000))}:${two(Math.floor(ms / 60000) % 60)}:${two(Math.floor(ms / 1000) % 60)}.${String(ms % 1000).padStart(3, '0')}`;
}

function captionsOf(root) {
  const setting = (name) => [...root.attributes].find(({ localName, namespaceURI }) => localName === name && namespaceURI)?.value.trim();
  if ((setting('timeBase') ?? 'media') !== 'media') return '';
  const [over, under] = (setting('frameRateMultiplier') ?? '1 1').split(/\s+/).map(Number);
  const frames = Number(setting('frameRate') ?? 30) * (over / under);
  const ticks = Number(setting('tickRate') ?? (setting('frameRate') ? frames * Number(setting('subFrameRate') ?? 1) : 1));
  const seconds = (value) => {
    const [, count, unit] = /^(\d+(?:\.\d+)?)([ft])$/.exec(value.trim()) ?? [];
    if (unit) return Number(count) / (unit === 'f' ? frames : ticks);
    const [, clock, frame] = /^(\d{2,}:[0-5]\d:[0-5]\d):(\d{2,}(?:\.\d+)?)$/.exec(value.trim()) ?? [];
    return clock ? mediaTime(clock) + Number(frame) / frames : (mediaTime(value) ?? Number.NaN);
  };
  const said = (node) =>
    [...node.childNodes].map((part) =>
      part.nodeType === Node.TEXT_NODE ? part.data.replace(/\s+/g, ' ')
      : part.localName === 'br' ? '\n'
      : part.localName === 'span' ? said(part) : '').join('');
  const cues = [];
  const visit = (node, start, end) => {
    const at = (name) => (node.hasAttribute(name) ? seconds(node.getAttribute(name)) : null);
    const [offset, until, duration] = ['begin', 'end', 'dur'].map(at);
    if ([offset, until, duration].some((value) => value !== null && !Number.isFinite(value))) return start;
    const begin = start + (offset ?? 0);
    const finish = Math.min(end, start + (until ?? Infinity), begin + (duration ?? Infinity));
    if (begin >= finish || cues.length >= MAX_CUES) return Math.min(end, begin);
    if (node.localName === 'p') {
      const lines = said(node).split('\n').map((line) => line.trim()).filter(Boolean);
      if (Number.isFinite(finish) && lines.length > 0)
        cues.push(`${vttTime(begin)} --> ${vttTime(finish)}\n${lines.join('\n').replaceAll('&', '&amp;').replaceAll('<', '&lt;').replaceAll('>', '&gt;')}`);
      return finish;
    }
    let last = begin;
    for (const child of node.children)
      if (TTML_BLOCKS.has(child.localName))
        last = Math.max(last, visit(child, node.getAttribute('timeContainer') === 'seq' ? last : begin, finish));
    return until === null && duration === null ? last : finish;
  };
  visit(root, 0, Infinity);
  return cues.length > 0 ? `WEBVTT\n\n${cues.join('\n\n')}\n` : '';
}

function narrator(cues, page, tell) {
  const audio = new Audio();
  audio.preload = 'none';
  let at = 0;
  let playing = false;
  let marked = null;
  let timer = 0;
  const mark = (anchor) => {
    const target = anchor ? page.getElementById(anchor) : null;
    if (target === marked) return;
    marked?.classList.remove('liquid-narrated');
    marked = target;
    if (!target) return;
    target.classList.add('liquid-narrated');
    const { top, bottom } = target.getBoundingClientRect();
    if (top < 0 || bottom > page.defaultView.innerHeight) target.scrollIntoView({ block: 'nearest', inline: 'nearest' });
  };
  const pause = () => {
    playing = false;
    clearInterval(timer);
    audio.pause();
  };
  const finish = (failed) => {
    pause();
    at = 0;
    audio.removeAttribute('src');
    mark(null);
    tell({ type: 'narration', playing, failed });
  };
  const play = (cue, resumed) => {
    const same = audio.getAttribute('src') === cue.src;
    if (!same) audio.src = cue.src;
    if (!same || !resumed) audio.currentTime = cue.begin;
    audio.play().catch((cause) => cause.name === 'AbortError' || !playing || finish(true));
  };
  const step = () => {
    const cue = cues[at];
    if (!playing || !cue) return;
    if (audio.ended || (!audio.seeking && cue.end !== null && audio.getAttribute('src') === cue.src && audio.currentTime >= cue.end)) {
      const next = cues[++at];
      if (!next) return finish(false);
      if (audio.ended || next.src !== cue.src || cue.end === null || Math.abs(next.begin - cue.end) > 0.02) play(next, false);
    }
    mark(cues[at].anchor);
  };
  audio.onerror = () => playing && finish(true);
  return {
    toggle: () => {
      if (playing) pause();
      else {
        playing = true;
        timer = setInterval(step, 50);
        play(cues[at], true);
      }
      tell({ type: 'narration', playing, failed: false });
    },
    stop: () => {
      if (!playing) return;
      pause();
      tell({ type: 'narration', playing, failed: false });
    },
  };
}
