/** The date picker works in Beijing time, whatever the machine's time zone is: Weibo's dates and
 * the labels on exports are Beijing dates, and the backend reads the window the same way. */

const WEIBO_UTC_OFFSET = "+08:00";

/** `YYYY-MM-DD` of `date` in the machine's local time zone. */
export function toYmd(date: Date): string {
  const year = date.getFullYear();
  const month = String(date.getMonth() + 1).padStart(2, "0");
  const day = String(date.getDate()).padStart(2, "0");
  return `${year}-${month}-${day}`;
}

export function todayYmd(): string {
  return toYmd(new Date());
}

/** The first second of `ymd` (YYYY-MM-DD) in Beijing time; 0 for no date. */
export function startOfDayTimestamp(ymd: string): number {
  if (!ymd) return 0;
  return Math.floor(new Date(`${ymd}T00:00:00${WEIBO_UTC_OFFSET}`).getTime() / 1000);
}

/** The last second of `ymd` in Beijing time; 0 for no date. */
export function endOfDayTimestamp(ymd: string): number {
  if (!ymd) return 0;
  return Math.floor(new Date(`${ymd}T23:59:59${WEIBO_UTC_OFFSET}`).getTime() / 1000);
}
