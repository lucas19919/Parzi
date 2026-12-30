/** The loading veil over a page tab. */
export interface Veil {
  url: string;
  loading: boolean;
  fresh: boolean;
}

export const NO_VEIL: Veil = { url: "", loading: false, fresh: false };

export interface VeilStep {
  veil: Veil;
  /** The address changed while no load was finishing: a fresh navigation began. */
  started: boolean;
  /** A load finished: loading went from true to false. */
  finished: boolean;
}

/** Advance the veil to the tab's current address and loading flag. Calling it again with the
 *  same values changes nothing, so it can run on every tab update. */
export function stepVeil(prev: Veil, url: string, loading: boolean): VeilStep {
  const finished = prev.loading && !loading;
  const started = !!url && url !== prev.url && !finished;
  const fresh = finished ? false : started ? true : prev.fresh;
  return { veil: { url, loading, fresh }, started, finished };
}
