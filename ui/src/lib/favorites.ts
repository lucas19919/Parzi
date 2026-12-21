import { writable } from "svelte/store";
import { readStrings, writeJSON } from "./storage.ts";

// Models starred in the picker: they sit at the top of it, in the order
// they were starred, on every composer.
const KEY = "parzi.favoriteModels.v1";

export const favoriteModels = writable<string[]>(readStrings(KEY));
favoriteModels.subscribe((list) => writeJSON(KEY, list));

/** The list with `model` starred, or unstarred if it was. */
export function toggled(list: string[], model: string): string[] {
  return list.includes(model) ? list.filter((m) => m !== model) : [...list, model];
}

export function toggleFavorite(model: string) {
  if (model) favoriteModels.update((list) => toggled(list, model));
}
