import type { Quote } from "./quotes";

type Sink = (quotes: Quote[]) => void;
let mainSink: Sink | null = null;

/** App registers where a highlight from a side-pane file lands in the Main composer. */
export function bindMainComposer(fn: Sink): () => void {
  mainSink = fn;
  return () => {
    if (mainSink === fn) mainSink = null;
  };
}

export function pushMainQuotes(quotes: Quote[]): void {
  mainSink?.(quotes);
}
