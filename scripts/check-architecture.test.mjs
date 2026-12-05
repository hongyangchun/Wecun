// @vitest-environment node
import { describe, expect, it } from "vitest";
import {
  expandRustUsePaths,
  findR19RustViolations,
  hasExportNetworkViolation,
  rustEnumWireValuesFromSource,
  rustStructsFromSource,
  tsUnionValuesFromSource,
} from "./check-architecture.mjs";

describe("R16: offline export boundary", () => {
  it("catches direct reqwest and services::weibo / services::image_store references", () => {
    expect(hasExportNetworkViolation("use reqwest::Client;")).toBe(true);
    expect(hasExportNetworkViolation("let c = reqwest::Client::new();")).toBe(true);
    expect(hasExportNetworkViolation("use crate::services::weibo::fetch;")).toBe(true);
    expect(hasExportNetworkViolation("crate::services::image_store::download();")).toBe(true);
  });

  it("catches single-line, multiline, nested, aliased, and relative grouped Rust imports", () => {
    expect(hasExportNetworkViolation("use crate::services::{cache, weibo};")).toBe(true);
    expect(
      hasExportNetworkViolation(`
        use crate::services::{
            cache,
            image_store,
        };
      `),
    ).toBe(true);
    expect(
      hasExportNetworkViolation(`
        use crate::services::{
            cache,
            weibo::{self, Client},
        };
      `),
    ).toBe(true);
    expect(
      hasExportNetworkViolation(`
        use crate::{
            error::AppError,
            services::{cache, image_store as img},
        };
      `),
    ).toBe(true);
    expect(hasExportNetworkViolation("use crate::services::{cache, weibo as w};")).toBe(true);
    expect(hasExportNetworkViolation("use super::{cache, weibo};")).toBe(true);
    expect(hasExportNetworkViolation("use super::super::image_store;")).toBe(true);
  });

  it("ignores comments, string literals, and unrelated modules", () => {
    expect(
      hasExportNetworkViolation(`
        // use crate::services::{cache, weibo};
        /* reqwest::Client; /* crate::services::image_store */ */
        use crate::services::{
            cache,
            // weibo,
            export,
        };
        use crate::models::{weibo, image_store};
        use crate::services::cache::{weibo, image_store};
        use crate::services::{cache::{weibo, image_store}, weibo_meta, image_store_mock};
        use super::{author_name, document_title};
        const URL: &str = "https://weibo.com/123";
        const RAW: &str = r#"use crate::services::weibo; reqwest::get"#;
      `),
    ).toBe(false);
  });

  it("expands nested grouped use trees accurately", () => {
    const paths = expandRustUsePaths(`
      use crate::services::{
          cache::{self, load},
          export as exp,
      };
    `);
    expect(paths).toEqual([
      "crate::services::cache",
      "crate::services::cache::load",
      "crate::services::export",
    ]);
  });
});

describe("R17: enum wire literal sync", () => {
  it("allows doc comments, blank lines, and other attributes between serde attrs and pub enum", () => {
    const rust = `
      #[derive(Debug, Clone, Serialize, Deserialize)]
      #[serde(
          rename_all = "kebab-case",
      )]
      /// Filter applied when collecting posts.

      #[allow(dead_code)]
      pub enum PostFilter {
          Original,
          AllPosts,
      }
    `;
    expect(rustEnumWireValuesFromSource(rust, "PostFilter")).toEqual(["original", "all-posts"]);
  });

  it("does not bleed rename_all from an earlier enum onto a later enum", () => {
    const rust = `
      #[serde(rename_all = "kebab-case")]
      pub enum Earlier {
          FooBar,
      }

      /// Later enum keeps PascalCase wire names.
      #[derive(Debug)]
      pub enum ProgressPhase {
          FetchingUserInfo,
          Complete,
      }
    `;
    expect(rustEnumWireValuesFromSource(rust, "ProgressPhase")).toEqual([
      "FetchingUserInfo",
      "Complete",
    ]);
  });

  it("handles inline #[serde(...)] prefixes and compound serde attributes on variants", () => {
    const rust = `
      #[derive(Debug, Clone, Serialize, Deserialize)]
      #[serde(rename_all = "kebab-case")]
      pub enum ExportFormat {
          #[serde(rename = "html")] Html,
          #[allow(dead_code)] #[serde(alias = "md", rename = "md-single")] MarkdownSingle,
          #[serde(
              alias = "rename = \\"ignored\\"",
              rename = "md-obsidian",
          )]
          /// Obsidian vault export.
          MarkdownObsidian,
          #[serde(alias = "raw")] PlainText,
      }
    `;
    expect(rustEnumWireValuesFromSource(rust, "ExportFormat")).toEqual([
      "html",
      "md-single",
      "md-obsidian",
      "plain-text",
    ]);
  });

  it("surfaces mismatches when Rust variant rename drifts from TS union", () => {
    const rust = `
      #[serde(rename_all = "kebab-case")]
      pub enum ExportFormat {
          #[serde(alias = "old", rename = "md-v2")] MarkdownSingle,
      }
    `;
    const ts = `export type ExportFormat = 'md-single';`;
    expect(rustEnumWireValuesFromSource(rust, "ExportFormat")).toEqual(["md-v2"]);
    expect(tsUnionValuesFromSource(ts, "ExportFormat")).toEqual(["md-single"]);
    expect(rustEnumWireValuesFromSource(rust, "ExportFormat")).not.toEqual(
      tsUnionValuesFromSource(ts, "ExportFormat"),
    );
  });

  it("parses single-quoted, double-quoted, and commented TS string unions", () => {
    const ts = `
      export type SingleQuoted = 'original' | 'all';
      export type MixedQuoted =
        | 'md-single' // legacy "md";
        | "md-obsidian" /* or 'obsidian'; */
        | 'html';
    `;
    expect(tsUnionValuesFromSource(ts, "SingleQuoted")).toEqual(["original", "all"]);
    expect(tsUnionValuesFromSource(ts, "MixedQuoted")).toEqual([
      "md-single",
      "md-obsidian",
      "html",
    ]);
  });
});

describe("R19: no cross-version compat shims on request structs", () => {
  it("catches multi-line and inline field serde shim attributes", () => {
    const rust = `
      #[derive(Debug, Clone, Serialize, Deserialize)]
      pub struct DownloadRequest {
          #[serde(
              default,
              alias = "user_id",
          )]
          /// Target user id.

          pub uid: String,
          #[serde(default = "default_min_text_length")]
          pub min_text_length: usize,
          #[serde(default)]
          pub fresh: bool,
      }

      #[derive(Debug, Clone, Serialize, Deserialize)]
      pub struct ExportRequest {
          pub extra_map: HashMap<String, Vec<usize>>,
          #[serde(alias = "dir")] pub output_dir: String,
          pub export_format: ExportFormat,
      }
    `;
    const violations = findR19RustViolations(rust);
    expect(violations).toHaveLength(2);
    expect(violations[0]).toContain("DownloadRequest.uid");
    expect(violations[1]).toContain("ExportRequest.output_dir");
  });

  it("catches struct-level #[serde(default)] (single-line, compound, and multi-line)", () => {
    const singleLine = `
      #[derive(Debug, Clone, Serialize, Deserialize)]
      #[serde(default)]
      pub struct DownloadRequest {
          pub uid: String,
      }
    `;
    expect(findR19RustViolations(singleLine)).toHaveLength(1);
    expect(findR19RustViolations(singleLine)[0]).toContain("DownloadRequest carries struct-level");

    const multiLineCompound = `
      #[serde(
          rename_all = "snake_case",
          default,
      )]
      /// Export request payload.

      #[derive(Debug, Clone, Serialize, Deserialize)]
      pub struct ExportRequest {
          pub output_dir: String,
          pub export_format: ExportFormat,
      }
    `;
    expect(findR19RustViolations(multiLineCompound)).toHaveLength(1);
    expect(findR19RustViolations(multiLineCompound)[0]).toContain("ExportRequest carries struct-level");

    const defaultFn = `
      #[serde(default = "default_export")]
      pub struct ExportRequest {
          pub output_dir: String,
      }
    `;
    expect(findR19RustViolations(defaultFn)).toHaveLength(1);
  });

  it("allows clean structs, legacy defaults, #[derive(Default)], comments, and rename = \"default\"", () => {
    const rust = `
      // #[serde(default)]
      /* #[serde(default)] */
      #[derive(Debug, Clone, Default, Serialize, Deserialize)]
      #[serde(deny_unknown_fields)]
      pub struct DownloadRequest {
          #[serde(rename = "default")]
          pub uid: String,
          #[serde(default = "default_min_text_length")]
          pub min_text_length: usize,
          #[serde(default)]
          pub fresh: bool,
      }

      #[derive(Debug, Clone, Serialize, Deserialize)]
      pub struct ExportRequest {
          /* #[serde(alias = "old")] */
          pub output_dir: String,
          pub export_format: ExportFormat,
      }
    `;
    expect(findR19RustViolations(rust)).toEqual([]);
  });

  it("does not bleed struct-level attributes from a preceding struct", () => {
    const rust = `
      #[serde(rename_all = "snake_case")]
      pub struct DateRange {
          pub start_timestamp: Option<i64>,
      }

      #[derive(Debug)]
      pub struct ExportRequest {
          pub output_dir: String,
      }
    `;
    const structs = rustStructsFromSource(rust);
    expect(structs.find((s) => s.name === "DateRange")?.serdeAttrs).toEqual([
      '#[serde(rename_all = "snake_case")]',
    ]);
    expect(structs.find((s) => s.name === "ExportRequest")?.serdeAttrs).toEqual([]);
  });
});
