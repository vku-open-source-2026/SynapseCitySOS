#!/usr/bin/env node
// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 VKU.VIC
/**
 * Extract user-facing English strings from portable SOS workspace plugins.
 *
 * Only display fields are extracted. Machine identifiers (`fields[].name`,
 * resource names, action ids) are deliberately excluded: translating them
 * would change submitted values or authorization targets.
 *
 * Usage:
 *   node scripts/plugin-i18n.mjs extract [--json]
 *   node scripts/plugin-i18n.mjs check <dictionary.json>
 */
import { readFileSync, readdirSync } from "node:fs";
import { join, dirname } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const pluginDir = join(root, "plugins");

function collect(plugin) {
  const strings = new Set();
  const add = (value) => {
    if (typeof value === "string" && value.trim()) strings.add(value.trim());
  };
  add(plugin.name);
  for (const widget of plugin.widgets || []) {
    add(widget.title);
    add(widget.text);
    for (const link of widget.links || []) add(link.label);
    for (const field of widget.fields || []) add(field.label);
  }
  return strings;
}

export function pluginStrings() {
  const result = new Set();
  for (const file of readdirSync(pluginDir).filter((name) => name.endsWith(".plugin.json"))) {
    const bundle = JSON.parse(readFileSync(join(pluginDir, file), "utf8"));
    for (const value of collect(bundle.plugin)) result.add(value);
  }
  return [...result].sort((a, b) => a.localeCompare(b));
}

const [command, argument] = process.argv.slice(2);
if (command === "extract") {
  const strings = pluginStrings();
  if (argument === "--json") {
    process.stdout.write(JSON.stringify(strings, null, 2) + "\n");
  } else {
    for (const value of strings) process.stdout.write(value + "\n");
  }
  process.stderr.write(`extracted ${strings.length} user-facing strings\n`);
} else if (command === "check") {
  if (!argument) {
    console.error("usage: node scripts/plugin-i18n.mjs check <dictionary.json>");
    process.exit(2);
  }
  const dictionary = JSON.parse(readFileSync(argument, "utf8"));
  const missing = pluginStrings().filter((value) => typeof dictionary[value] !== "string" || !dictionary[value].trim());
  if (missing.length) {
    console.error(`missing ${missing.length} translation(s):`);
    for (const value of missing.slice(0, 50)) console.error(`- ${value}`);
    process.exit(1);
  }
  console.log(`all ${pluginStrings().length} user-facing plugin strings are translated`);
} else {
  console.error("usage: node scripts/plugin-i18n.mjs extract [--json] | check <dictionary.json>");
  process.exit(2);
}
