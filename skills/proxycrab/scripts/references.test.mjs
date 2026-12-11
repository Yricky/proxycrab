import assert from "node:assert/strict";
import { readFile, readdir } from "node:fs/promises";
import test from "node:test";

const root = new URL("../", import.meta.url);
const referenceDir = new URL("references/", root);
const skill = await readFile(new URL("SKILL.md", root), "utf8");
const fixture = JSON.parse(await readFile(new URL("evals/fixtures/multi-header-capture.json", root), "utf8")).data;
const references = await Promise.all((await readdir(referenceDir))
  .filter((name) => name.endsWith(".md"))
  .map(async (name) => ({ name, url: new URL(name, referenceDir), text: await readFile(new URL(name, referenceDir), "utf8") })));
const prose = (text) => text.replace(/```[\s\S]*?```/g, "");
const slug = (heading) => heading.toLowerCase().replace(/[^\p{L}\p{N}_ -]/gu, "").replace(/ /g, "-");

test("Skill References links every reference document's second-level sections", () => {
  const navigation = skill.slice(skill.indexOf("\n## References\n"));
  for (const { name, text } of references) {
    const headings = [...prose(text).matchAll(/^## (.+)$/gm)];
    assert.ok(headings.length, `${name} needs navigable sections`);
    for (const [, heading] of headings) {
      assert.ok(navigation.includes(`(references/${name}#${slug(heading)})`), `${name}: ${heading}`);
    }
  }
  assert.ok(navigation.includes("(references/session-page-backend.d.ts)"));
});

test("Skill and reference Markdown links resolve to existing files and headings", async () => {
  for (const { url, text } of [{ url: new URL("SKILL.md", root), text: skill }, ...references]) {
    for (const [, destination] of prose(text).matchAll(/\]\(([^)]+)\)/g)) {
      if (/^[a-z]+:/i.test(destination)) continue;
      const [file, anchor] = destination.split("#");
      const target = file ? new URL(file, url) : url;
      const content = await readFile(target, "utf8");
      if (anchor) {
        const headings = [...prose(content).matchAll(/^#{1,6} (.+)$/gm)].map(([, heading]) => slug(heading));
        assert.ok(headings.includes(anchor), `${url.pathname}: ${destination}`);
      }
    }
  }
});

test("HTTP capture example defines HTTP side names and repeated header entries", () => {
  const http = references.find(({ name }) => name === "http-api.md").text;
  const section = http.split("### `GET /api/logs/{id}?session_id=3`")[1];
  const example = JSON.parse(section.match(/```json\n([\s\S]*?)\n```/)[1]);
  for (const capture of [example, fixture]) {
    assert.equal(capture.req, undefined);
    assert.equal(capture.resp, undefined);
    for (const side of [capture.request, capture.response]) {
      assert.ok(Array.isArray(side.headers));
      assert.ok(side.headers.every(({ name, value }) => typeof name === "string" && typeof value === "string"));
    }
    assert.equal(capture.request.headers.filter(({ name }) => name.toLowerCase() === "cookie").length, 2);
  }
});

test("detail layouts are client-local and do not create a management API or Session-view mutation", () => {
  const http = references.find(({ name }) => name === "http-api.md").text;
  const section = http.split("### Client-local HTTP detail layout")[1]?.split("### ")[0] ?? "";
  assert.ok(section.includes("proxycrab.detailLayout"));
  assert.ok(section.includes("no management API"));
  assert.ok(section.includes("Monaco language"));
  assert.ok(section.includes("existing named column scripts"));
  assert.ok(section.includes("does not replace the Session table view"));
  assert.ok(section.includes("Breakpoint and WebSocket"));
  assert.ok(section.includes("main page's tab-bar"));
  assert.ok(section.includes("no layout editing entry"));
  assert.ok(section.includes("checkmark saves and exits"));
  assert.ok(section.includes("discards the draft without confirmation"));
  assert.ok(section.includes("retaining at least one"));
  assert.ok(section.includes("separate\ndrag and delete buttons"));
  assert.ok(section.includes("compact 32px content-type row"));
});

test("DSL SQL optimization documents semantic safeguards and unchanged query contracts", async () => {
  const dsl = references.find(({ name }) => name === "filter-dsl.md").text;
  const section = dsl.split("## SQL pushdown and query performance")[1]?.split("\n## ")[0] ?? "";
  for (const text of ["ext'0504'", "NULL", "128", "in_progress_ids", "explicit-ID", "redaction", "mixed OR", "Code remains a string", "URI predicates", "SQL-rejected", "compilation"]) {
    assert.ok(section.toLowerCase().includes(text.toLowerCase()), `missing SQL safeguard: ${text}`);
  }
  const evals = JSON.parse(await readFile(new URL("evals/evals.json", root), "utf8"));
  assert.ok(evals.evals.some(({ prompt, expected_output }) => prompt.includes("SQL pushdown") && expected_output.includes("ext'0504'") && expected_output.includes("SQL-rejected")));
});

test("Skill routes HTTP capture fields to the reference instead of redefining them", () => {
  assert.doesNotMatch(skill, /request_interceptors|response_interceptors|active_netlog/);
  assert.ok(skill.includes("(references/http-api.md#capture-logs)"));
  assert.ok(skill.includes("(references/lua-api.md#read-only-capture-model)"));
});
