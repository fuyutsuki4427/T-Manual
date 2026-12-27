import { onScopeDispose, shallowReactive } from 'vue';

// A chapter's numeric id is meaningful only inside one language/source snapshot.
// Clearing the map invalidates in-flight requests as well as completed values.
export function useChapterCache<T>(fetch: (id: number) => Promise<T>, describe: (error: unknown) => string) {
  const values = shallowReactive<Record<number, T>>({});
  const errors = shallowReactive<Record<number, string>>({});
  const loading = shallowReactive(new Set<number>());
  const pending = new Map<number, Promise<void>>();

  function load(id: number): Promise<void> {
    if (id in values) return Promise.resolve();
    const existing = pending.get(id);
    if (existing) return existing;
    loading.add(id);
    delete errors[id];
    const request = fetch(id).then(
      value => {
        if (pending.get(id) === request) values[id] = value;
      },
      error => {
        if (pending.get(id) === request) errors[id] = describe(error);
      }
    ).finally(() => {
      if (pending.get(id) !== request) return;
      loading.delete(id);
      pending.delete(id);
    });
    pending.set(id, request);
    return request;
  }

  function retain(ids: Set<number>) {
    for (const id of pending.keys()) {
      if (!ids.has(id)) {
        pending.delete(id);
        loading.delete(id);
      }
    }
    for (const key of Object.keys(values)) {
      if (!ids.has(Number(key))) delete values[Number(key)];
    }
    for (const key of Object.keys(errors)) {
      if (!ids.has(Number(key))) delete errors[Number(key)];
    }
  }

  function clear() {
    retain(new Set());
  }

  onScopeDispose(clear);
  return { values, errors, loading, load, retain, clear };
}
