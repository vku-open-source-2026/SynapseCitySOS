// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 VKU.VIC
import { readFileSync } from 'node:fs';
const schema = JSON.parse(readFileSync(
  new URL('../../apps/sos-service/src/domain/cap-alert.schema.json', import.meta.url),
  'utf8',
));

function validateCapSemantics(alert) {
  const time = (value) => value ? Date.parse(value) : null;
  const sent = time(alert.sent);
  for (const reference of alert.references ?? []) {
    if ((reference.sender === alert.sender && reference.identifier === alert.identifier)
        || (sent !== null && time(reference.sent) > sent)) {
      return false;
    }
  }

  const point = (value) => {
    const parts = value.split(',');
    if (parts.length !== 2 || parts.some((part) => !part.trim())) return null;
    const [lat, lng] = parts.map(Number);
    return Math.abs(lat) <= 90 && Math.abs(lng) <= 180 ? [lat, lng] : null;
  };

  for (const info of alert.info ?? []) {
    const effective = time(info.effective) ?? sent;
    if (effective !== null && info.expires && time(info.expires) <= effective) return false;
    for (const area of info.area ?? []) {
      for (const polygon of area.polygon ?? []) {
        const coordinates = polygon.trim().split(/\s+/).map(point);
        if (coordinates.length < 4 || coordinates.some((coordinate) => !coordinate)) return false;
        const first = coordinates[0];
        const last = coordinates.at(-1);
        if (first[0] !== last[0] || first[1] !== last[1]) return false;
      }
      for (const circle of area.circle ?? []) {
        const parts = circle.trim().split(/\s+/);
        const radius = Number(parts[1]);
        if (parts.length !== 2 || !point(parts[0]) || !Number.isFinite(radius) || radius < 0) return false;
      }
      if (area.ceiling !== undefined && area.ceiling < area.altitude) return false;
    }
  }
  return true;
}

// This evaluator covers the JSON Schema keywords used by the public CAP
// profile. The workflow sandbox has no module loader or network access.
function validSchema(schema, value, root) {
  const owns = (object, name) => Object.prototype.hasOwnProperty.call(object, name);
  const equal = (left, right) => {
    if (left === right) return true;
    if (!left || !right || typeof left !== 'object' || typeof right !== 'object'
        || Array.isArray(left) !== Array.isArray(right)) return false;
    const keys = Object.keys(left);
    return keys.length === Object.keys(right).length
      && keys.every((key) => owns(right, key) && equal(left[key], right[key]));
  };
  if (schema.$ref) {
    const ref = schema.$ref.split('/').at(-1);
    return owns(root.$defs, ref) && validSchema(root.$defs[ref], value, root);
  }
  if (owns(schema, 'const') && !equal(schema.const, value)) return false;
  if (schema.enum && !schema.enum.includes(value)) return false;
  if (schema.not && validSchema(schema.not, value, root)) return false;
  if (schema.allOf && !schema.allOf.every((rule) => validSchema(rule, value, root))) return false;
  if (schema.if && validSchema(schema.if, value, root)
      && schema.then && !validSchema(schema.then, value, root)) return false;

  const type = Array.isArray(value) ? 'array' : value === null ? 'null' : typeof value;
  if (schema.type && schema.type !== type
      && !(schema.type === 'integer' && Number.isInteger(value))) return false;
  if (type === 'object') {
    if (schema.required?.some((key) => !owns(value, key))) return false;
    for (const [key, required] of Object.entries(schema.dependentRequired ?? {})) {
      if (owns(value, key) && required.some((name) => !owns(value, name))) return false;
    }
    const properties = schema.properties ?? {};
    for (const key of Object.keys(value)) {
      if (!owns(properties, key)) {
        if (schema.additionalProperties === false) return false;
      } else if (!validSchema(properties[key], value[key], root)) return false;
    }
  }
  if (type === 'array') {
    if (value.length < (schema.minItems ?? 0)) return false;
    if (schema.items && !value.every((item) => validSchema(schema.items, item, root))) return false;
    if (schema.uniqueItems && value.some((item, index) => value.slice(0, index).some((other) => equal(item, other)))) return false;
  }
  if (type === 'string') {
    if ([...value].length < (schema.minLength ?? 0)) return false;
    if (schema.pattern && !new RegExp(schema.pattern, 'u').test(value)) return false;
    if (schema.format === 'date-time') {
      const stamp = /^(\d{4})-(\d{2})-(\d{2})T(\d{2}):(\d{2}):(\d{2})(?:\.\d+)?(?:Z|[+-]\d{2}:\d{2})$/i.exec(value);
      if (!stamp || !Number.isFinite(Date.parse(value))) return false;
      const [, year, month, day] = stamp;
      const days = new Date(0);
      days.setUTCFullYear(Number(year), Number(month), 0);
      if (+month < 1 || +month > 12 || +day < 1 || +day > days.getUTCDate()) return false;
    }
    if (schema.format === 'uri' && !/^https?:\/\/[^\s/?#]+(?:[^\s]*)$/.test(value)) return false;
  }
  if (type === 'number' && (!Number.isFinite(value) || value < (schema.minimum ?? -Infinity))) return false;
  return true;
}

export function capAlertValidatorCode() {
  return `const capAlertSchema = ${JSON.stringify(schema)};\n${validSchema.toString()}\n${validateCapSemantics.toString()}\nconst sosCapSchema = (value) => validSchema(capAlertSchema, value, capAlertSchema);\n`;
}
