/** What the app remembers between runs, in the window's localStorage. Nothing here is valuable
 * on its own: the backups and the session live on disk, under the backend's care. */

import type { DownloadRange, PostFilter, RecentTarget } from "../types/contracts";

export const SETTINGS_KEY = "weibo-dl-settings";
export const RECENT_TARGETS_KEY = "wecun-recent-targets";
export const MAX_RECENT_TARGETS = 5;

/** The form settings that survive a restart. */
export interface SavedSettings {
  postFilter?: PostFilter;
  includeImages?: boolean;
  downloadRange?: DownloadRange;
  ignoreDeleted?: boolean;
  minTextLength?: number;
  outputDir?: string;
}

export function loadSettings(): SavedSettings {
  const raw = readJson<Record<string, unknown>>(SETTINGS_KEY);
  return raw && typeof raw === "object" ? (raw as SavedSettings) : {};
}

export function saveSettings(settings: SavedSettings): void {
  writeJson(SETTINGS_KEY, settings);
}

export function loadRecentTargets(): RecentTarget[] {
  const raw = readJson<unknown>(RECENT_TARGETS_KEY);
  if (!Array.isArray(raw)) return [];
  return raw
    .filter(
      (item): item is RecentTarget =>
        Boolean(item) && typeof (item as RecentTarget).uid === "string" && typeof (item as RecentTarget).screenName === "string",
    )
    .slice(0, MAX_RECENT_TARGETS);
}

export function saveRecentTargets(items: RecentTarget[]): void {
  writeJson(RECENT_TARGETS_KEY, items.slice(0, MAX_RECENT_TARGETS));
}

function readJson<T>(key: string): T | null {
  try {
    const raw = localStorage.getItem(key);
    return raw ? (JSON.parse(raw) as T) : null;
  } catch {
    // Storage can be unavailable or hold anything; a missing preference is fine.
    return null;
  }
}

function writeJson(key: string, value: unknown): void {
  try {
    localStorage.setItem(key, JSON.stringify(value));
  } catch {
    // A full or unavailable storage only means the preference is not remembered.
  }
}
