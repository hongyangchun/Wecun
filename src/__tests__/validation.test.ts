import { describe, expect, it } from "vitest";
import {
  buildDownloadRequest,
  extractUidFromUrl,
  isValidProfileUrl,
} from "../lib/validation";
import { endOfDayTimestamp, startOfDayTimestamp } from "../lib/date";

const uidExtractionCases: Array<[string, string]> = [
  ["2166767661", "2166767661"],
  [" https://www.weibo.com/u/2166767661 ", "2166767661"],
  ["weibo.com/u/2166767661", "2166767661"],
  ["https://m.weibo.com/profile/2166767661", "2166767661"],
  ["https://weibo.com/2166767661", "2166767661"],
  ["https://weibo.com/p/1005052166767661?uid=2166767661", "2166767661"],
  ["not a url /u/2166767661?foo=bar", "2166767661"],
];

const invalidUidExtractionInputs: string[] = [
  "",
  "abcde",
  "https://weibo.com/u/not-a-uid",
  "https://weibo.com/profile/1234",
  "https://example.com/user/abcdef",
];

const validProfileInputs: string[] = [
  "2166767661",
  "https://www.weibo.com/u/2166767661",
  "weibo.com/profile/2166767661",
  "https://weibo.com/2166767661",
];

const invalidProfileInputs: string[] = ["", "weibo.com/profile/not-valid", "uid=12", "hello world"];

describe("validation utilities", () => {
  describe("extractUidFromUrl", () => {
    it.each(uidExtractionCases)("extracts uid from %s", (input: string, expected: string) => {
      expect(extractUidFromUrl(input)).toBe(expected);
    });

    it.each(invalidUidExtractionInputs)("returns null for invalid input %s", (input: string) => {
      expect(extractUidFromUrl(input)).toBeNull();
    });
  });

  describe("isValidProfileUrl", () => {
    it.each(validProfileInputs)("returns true for %s", (input: string) => {
      expect(isValidProfileUrl(input)).toBe(true);
    });

    it.each(invalidProfileInputs)("returns false for %s", (input: string) => {
      expect(isValidProfileUrl(input)).toBe(false);
    });
  });


  describe("date conversion", () => {
    it("converts start dates to 00:00:00 +08:00 timestamps", () => {
      expect(startOfDayTimestamp("")).toBe(0);
      expect(startOfDayTimestamp("2024-01-01")).toBe(1704038400);
    });

    it("converts end dates to 23:59:59 +08:00 timestamps", () => {
      expect(endOfDayTimestamp("")).toBe(0);
      expect(endOfDayTimestamp("2024-01-01")).toBe(1704124799);
    });
  });

  describe("buildDownloadRequest", () => {
    it("builds a ranged request with timestamps and trimmed credentials", () => {
      expect(
        buildDownloadRequest({
          uid: " 2166767661 ",
          filter: "original",
          includeImages: true,
          downloadRange: "range",
          dateStart: "2024-01-01",
          dateEnd: "2024-01-31",
          outputDir: "/tmp/weibo",
          ignoreDeleted: true,
          minTextLength: 20,
          sourceType: "profile",
          fresh: false,
        }),
      ).toEqual({
        uid: "2166767661",
        filter: "original",
        include_images: true,
        date_range: {
          start_timestamp: 1704038400,
          end_timestamp: 1706716799,
        },
        output_dir: "/tmp/weibo",
        ignore_deleted: true,
        min_text_length: 20,
        source_type: "profile",
        fresh: false,
      });
    });

    it("builds an all-date request with null timestamps", () => {
      expect(
        buildDownloadRequest({
          uid: "2166767661",
          filter: "all",
          includeImages: false,
          downloadRange: "all",
          dateStart: "2024-01-01",
          dateEnd: "2024-01-31",
          outputDir: "/tmp/weibo",
          ignoreDeleted: false,
          minTextLength: 0,
          sourceType: "profile",
          fresh: false,
        }),
      ).toEqual({
        uid: "2166767661",
        filter: "all",
        include_images: false,
        date_range: {
          start_timestamp: null,
          end_timestamp: null,
        },
        output_dir: "/tmp/weibo",
        ignore_deleted: false,
        min_text_length: 0,
        source_type: "profile",
        fresh: false,
      });
    });

    it("ignores the date range for favorites, which has no range control", () => {
      expect(
        buildDownloadRequest({
          uid: "",
          filter: "all",
          includeImages: false,
          downloadRange: "range",
          dateStart: "2024-01-01",
          dateEnd: "2024-01-31",
          outputDir: "/tmp/weibo",
          ignoreDeleted: false,
          minTextLength: 0,
          sourceType: "favorites",
          fresh: false,
        }).date_range,
      ).toEqual({ start_timestamp: null, end_timestamp: null });
    });

    it("passes on the request to start over instead of updating an existing backup", () => {
      const values = {
        uid: "2166767661",
        filter: "all" as const,
        includeImages: false,
        downloadRange: "all" as const,
        dateStart: "",
        dateEnd: "",
        outputDir: "/tmp/weibo",
        ignoreDeleted: false,
        minTextLength: 0,
        sourceType: "profile" as const,
        fresh: true,
      };

      expect(buildDownloadRequest(values).fresh).toBe(true);
      expect(buildDownloadRequest({ ...values, fresh: false }).fresh).toBe(false);
    });
  });
});
