import { setTimeout as delay } from 'node:timers/promises';
import { reason } from '../catalog/errors.mjs';

export function playbackRace() {
  const controller = new AbortController();
  const { signal } = controller;
  const proceed = Promise.withResolvers();
  const result = Promise.withResolvers();
  const started = performance.now();
  const waiting = [];
  let active = 0, released = false;

  function release() {
    released = true;
    proceed.resolve();
  }

  async function wait(milliseconds) {
    if (released || signal.aborted) return;
    const remaining = started + milliseconds - performance.now();
    if (remaining > 0) await Promise.race([proceed.promise, delay(remaining, undefined, { signal })]);
  }

  async function transfer(operation) {
    if (active >= 2) await new Promise(resolve => waiting.push(resolve));
    else active++;
    try {
      signal.throwIfAborted();
      const path = await operation(signal);
      if (path && !signal.aborted) {
        result.resolve(path);
        controller.abort();
        release();
      }
    } finally {
      const next = waiting.shift();
      if (next) next();
      else active--;
    }
  }

  function run(jobs, failure) {
    const attempts = jobs.map(async job => {
      try {
        await job();
      } catch (error) {
        if (signal.aborted) return;
        if (['disk', 'ffmpeg'].includes(reason(error))) {
          result.reject(error);
          controller.abort();
          release();
        }
      }
    });
    Promise.all(attempts).then(() => {
      if (!signal.aborted) {
        result.reject(failure());
        controller.abort();
        release();
      }
    });
    return result.promise;
  }

  return { signal, wait, release, transfer, run };
}
