import { PreviewError } from './failure.js';
export class Transfer {
  value;
  transfer;
  constructor(value, transfer) {
    this.value = value;
    this.transfer = transfer;
  }
}
export class SupersededError extends Error {}
class ClosedError extends Error {}
export function createWorkerClient(worker) {
  const pending = new Map();
  const state = { next: 0, failure: undefined };
  const fail = (error) => {
    state.failure ??= error;
    pending.forEach((call) => call.reject(error));
    pending.clear();
    worker.terminate();
  };
  worker.addEventListener('message', (event) => {
    const call = pending.get(event.data.id);
    if (!call) {
      if (event.data.ok) closeBitmaps(event.data.transferred);
      return;
    }
    pending.delete(event.data.id);
    call.settle(event.data);
  });
  worker.addEventListener('error', (event) =>
    fail(
      event.message
        ? new ClosedError(event.message)
        : new PreviewError('office-engine-stopped'),
    ),
  );
  worker.addEventListener('messageerror', () => fail(new PreviewError('office-engine-unreadable')));
  return {
    call(method, input, options = {}) {
      if (state.failure) return Promise.reject(state.failure);
      if (options.signal?.aborted)
        return Promise.reject(new ClosedError('The call was aborted'));
      const id = ++state.next;
      return new Promise((resolve, reject) => {
        const timeout = setTimeout(() => fail(new PreviewError('office-timeout')), 30_000);
        const abort = () => {
          clearTimeout(timeout);
          pending.delete(id);
          reject(new ClosedError('The call was aborted'));
          worker.postMessage({ cancel: id }, []);
        };
        options.signal?.addEventListener('abort', abort, { once: true });
        pending.set(id, {
          settle: (response) => {
            clearTimeout(timeout);
            options.signal?.removeEventListener('abort', abort);
            if (!response.ok)
              return reject(
                response.superseded
                  ? new SupersededError(response.message)
                  : response.code
                    ? new PreviewError(response.code)
                    : new Error(response.message),
              );
            resolve(response.value);
          },
          reject: (error) => {
            clearTimeout(timeout);
            options.signal?.removeEventListener('abort', abort);
            reject(error);
          },
        });
        worker.postMessage({ id, method, key: options.key, input }, [...(options.transfer ?? [])]);
      });
    },
    failed: () => state.failure !== undefined,
    close() {
      fail(new ClosedError('The Office engine was closed'));
    },
  };
}
export function serveWorker(handlers) {
  const queue = [];
  const state = { running: false, current: undefined };
  const reply = (response, transfer = []) => self.postMessage(response, { transfer: [...transfer] });
  const run = async () => {
    if (state.running) return;
    state.running = true;
    while (queue.length > 0) {
      await new Promise((resolve) => setTimeout(resolve));
      const request = queue.shift();
      if (!request) break;
      const handler = handlers[request.method];
      const controller = new AbortController();
      state.current = { id: request.id, controller };
      if (!handler) {
        reply({
          id: request.id,
          ok: false,
          superseded: false,
          message: `Unknown method ${request.method}`,
        });
        continue;
      }
      const input = request.input;
      await Promise.resolve()
        .then(() => handler(input, controller.signal))
        .then(
          (result) => {
            const transfer = result instanceof Transfer ? result.transfer : [];
            if (controller.signal.aborted) return closeBitmaps(transfer);
            reply(
              {
                id: request.id,
                ok: true,
                value: result instanceof Transfer ? result.value : result,
                transferred: transfer,
              },
              transfer,
            );
          },
          (cause) => {
            if (controller.signal.aborted) return;
            reply({
              id: request.id,
              ok: false,
              superseded: false,
              ...(cause instanceof PreviewError
                ? { code: cause.code, message: cause.code }
                : { message: cause instanceof Error ? cause.message : String(cause) }),
            });
          },
        );
    }
    state.running = false;
    state.current = undefined;
  };
  self.addEventListener('message', (event) => {
    if ('file' in event.data) return;
    if ('cancel' in event.data) {
      const id = event.data.cancel;
      const queued = queue.findIndex((request) => request.id === id);
      if (queued !== -1) queue.splice(queued, 1);
      if (state.current?.id === id) state.current.controller.abort();
      return;
    }
    const key = event.data.key;
    const replaced = key === undefined ? -1 : queue.findIndex((request) => request.key === key);
    if (replaced !== -1) {
      const [old] = queue.splice(replaced, 1);
      if (old) reply({ id: old.id, ok: false, superseded: true, message: 'Replaced by a newer call' });
    }
    queue.push(event.data);
    void run();
  });
}
function closeBitmaps(transfer) {
  transfer.forEach((item) => {
    if (item instanceof ImageBitmap) item.close();
  });
}
