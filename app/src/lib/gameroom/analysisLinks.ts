// Chat links to analysis files: a page with its `analysis.json` beside it
// (such as a bot's analysis of a game), or the file itself. The backend
// asks for a file's first bytes, only for links that could be one.
import { api } from '../api';

const files = new Map<string, Promise<string | null>>();

/** The analysis file `url` leads to, or null. Asked once a link for this
 * window; a failure is null. */
export function analysisFileFor(url: string): Promise<string | null> {
  let found = files.get(url);
  if (!found) {
    found = api.analysisLink(url).catch(() => null);
    files.set(url, found);
  }
  return found;
}
