import type { Answer, Sources } from './app.contract.d.ts';

export const grants = '';

// modules/apple/Firmob.swift answers these, from the Rust engine.
const sources: Sources = {
  engine: (_args, _store, _storage, native) => {
    native!.watch('state');
    return native!.call({ cmd: 'state' }) as never;
  },
  start: ([deviceId, plugin, action, serial], _store, _storage, native) =>
    native!.call({ cmd: 'start', deviceId, plugin, action, serial }) as never,
  install: (_args, _store, _storage, native) => native!.call({ cmd: 'install' }) as never,
  dismiss: (_args, _store, _storage, native) => native!.call({ cmd: 'dismiss' }) as never,
};
export const answer: Answer = (source, args, store, storage, native) => sources[source](args, store, storage, native);
