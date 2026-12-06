// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 VKU.VIC

export const PUBLIC_SOS_API_BASE_URL = "https://sos.synapsecity.sbs/v1/public";

export function getRuntimeSosApiV1Base(): string {
  const envUrl = (import.meta as { env?: Record<string, string | undefined> }).env?.VITE_BASE_API_URL;
  const raw = (envUrl || "/v1").trim();
  const normalized = raw.replace(/\/+$/, "");
  return normalized || "/v1";
}

export function getRuntimeSosPublicBase(): string {
  return `${getRuntimeSosApiV1Base()}/public`;
}

export type SosEndpointKey =
  | "ngsiEntities"
  | "ngsiEntity"
  | "ngsiTypes"
  | "ngsiAttributes"
  | "ngsiEvents"
  | "ngsiHazards"
  | "ngsiShelters";

export interface SosParamDef {
  name: string;
  where: "path" | "query";
  desc: string;
  defaultValue?: string;
  presets?: string[];
  placeholder?: string;
}

export interface SosNgsiEndpoint {
  key: SosEndpointKey;
  group: "core" | "domain";
  method: "GET";
  path: string;
  displayPath?: string;
  fixedQuery?: Record<string, string>;
  title: string;
  description: string;
  params?: SosParamDef[];
  defaultAccept: "application/ld+json" | "application/json";
  supportsAccept: boolean;
}

export interface SosTestInput {
  params: Record<string, string>;
  accept: string;
}

export interface SosValidationCheck {
  id: "http" | "pddl" | "jsonld";
  passed: boolean;
  detail: string;
}

export interface SosTestExecutionResult {
  endpointKey: SosEndpointKey;
  method: "GET";
  requestUrl: string;
  displayUrl: string;
  status: number;
  statusText: string;
  ok: boolean;
  durationMs: number;
  headers: Record<string, string>;
  rawBody: string;
  parsedBody: unknown;
  error?: string;
  checks: SosValidationCheck[];
  timestamp: string;
}

export interface SosAgentSuggestion {
  endpointKey: SosEndpointKey;
  params?: Record<string, string>;
  accept?: string;
}

export const SOS_CORE_ENDPOINTS: SosNgsiEndpoint[] = [
  {
    key: "ngsiEntities",
    group: "core",
    method: "GET",
    path: "/ngsi-ld/v1/entities",
    title: "Truy vấn thực thể ETSI NGSI-LD v1",
    description:
      "Truy vấn thực thể mở của SynapseCitySOS (EmergencyEvent, HazardAlert, EmergencyShelter) theo chuẩn application/ld+json hoặc JSON rút gọn (options=keyValues).",
    params: [
      {
        name: "type",
        where: "query",
        desc: "Loại thực thể (EmergencyEvent | HazardAlert | EmergencyShelter)",
        defaultValue: "HazardAlert",
        presets: ["HazardAlert", "EmergencyEvent", "EmergencyShelter"],
        placeholder: "HazardAlert",
      },
      {
        name: "options",
        where: "query",
        desc: "Truyền keyValues để nhận dạng JSON rút gọn",
        defaultValue: "",
        presets: ["", "keyValues"],
        placeholder: "keyValues",
      },
      {
        name: "hours",
        where: "query",
        desc: "Cửa sổ thời gian lọc HazardAlert (giờ, mặc định 72)",
        defaultValue: "72",
        presets: ["24", "72", "168"],
      },
      {
        name: "limit",
        where: "query",
        desc: "Số thực thể tối đa (1–500)",
        defaultValue: "5",
        presets: ["2", "5", "10"],
      },
      {
        name: "offset",
        where: "query",
        desc: "Số thực thể bỏ qua",
        defaultValue: "0",
      },
    ],
    defaultAccept: "application/ld+json",
    supportsAccept: true,
  },
  {
    key: "ngsiEntity",
    group: "core",
    method: "GET",
    path: "/ngsi-ld/v1/entities/{entityId}",
    title: "Chi tiết một thực thể NGSI-LD theo URN",
    description:
      "Tra cứu thực thể đơn theo URN (urn:ngsi-ld:HazardAlert:..., EmergencyEvent:..., EmergencyShelter:...). Trả lỗi RFC 7807 application/problem+json nếu không tìm thấy.",
    params: [
      {
        name: "entityId",
        where: "path",
        desc: "URN thực thể NGSI-LD",
        defaultValue: "urn:ngsi-ld:HazardAlert:test-id",
        presets: [
          "urn:ngsi-ld:HazardAlert:test-id",
          "urn:ngsi-ld:EmergencyEvent:test-id",
          "urn:ngsi-ld:EmergencyShelter:SH-01",
        ],
        placeholder: "urn:ngsi-ld:HazardAlert:...",
      },
      {
        name: "options",
        where: "query",
        desc: "Truyền keyValues để nhận dạng rút gọn",
        defaultValue: "",
        presets: ["", "keyValues"],
      },
    ],
    defaultAccept: "application/ld+json",
    supportsAccept: true,
  },
  {
    key: "ngsiTypes",
    group: "core",
    method: "GET",
    path: "/ngsi-ld/v1/types",
    title: "Danh mục EntityTypeList",
    description:
      "Liệt kê các kiểu thực thể NGSI-LD đang công khai của SynapseCitySOS: EmergencyEvent, HazardAlert và EmergencyShelter.",
    defaultAccept: "application/ld+json",
    supportsAccept: true,
  },
  {
    key: "ngsiAttributes",
    group: "core",
    method: "GET",
    path: "/ngsi-ld/v1/attributes",
    title: "Danh mục AttributeList",
    description:
      "Liệt kê tất cả thuộc tính Property & GeoProperty có mặt trong các thực thể mở SOS NGSI-LD.",
    defaultAccept: "application/ld+json",
    supportsAccept: true,
  },
];

export const SOS_DOMAIN_ENDPOINTS: SosNgsiEndpoint[] = [
  {
    key: "ngsiHazards",
    group: "domain",
    method: "GET",
    path: "/ngsi-ld/v1/entities",
    displayPath: "/ngsi-ld/v1/entities?type=HazardAlert",
    fixedQuery: { type: "HazardAlert" },
    title: "Cảnh báo thiên tai (HazardAlert)",
    description:
      "Truy vấn cảnh báo thiên tai (lũ, bão, sạt lở, thời tiết nguy hiểm) dưới dạng thực thể NGSI-LD HazardAlert kèm GeoProperty location.",
    params: [
      {
        name: "hours",
        where: "query",
        desc: "Khoảng thời gian gần nhất (giờ)",
        defaultValue: "72",
        presets: ["24", "72", "168"],
      },
      {
        name: "options",
        where: "query",
        desc: "Truyền keyValues để nhận dạng rút gọn",
        defaultValue: "keyValues",
        presets: ["", "keyValues"],
      },
      {
        name: "limit",
        where: "query",
        desc: "Số thực thể tối đa",
        defaultValue: "5",
        presets: ["2", "5", "10"],
      },
    ],
    defaultAccept: "application/ld+json",
    supportsAccept: true,
  },
  {
    key: "ngsiEvents",
    group: "domain",
    method: "GET",
    path: "/ngsi-ld/v1/entities",
    displayPath: "/ngsi-ld/v1/entities?type=EmergencyEvent",
    fixedQuery: { type: "EmergencyEvent" },
    title: "Sự kiện khẩn cấp (EmergencyEvent)",
    description:
      "Truy vấn các sự kiện khẩn cấp đang công bố dưới dạng thực thể NGSI-LD EmergencyEvent.",
    params: [
      {
        name: "options",
        where: "query",
        desc: "Truyền keyValues để nhận dạng rút gọn",
        defaultValue: "keyValues",
        presets: ["", "keyValues"],
      },
      {
        name: "limit",
        where: "query",
        desc: "Số thực thể tối đa",
        defaultValue: "5",
        presets: ["2", "5", "10"],
      },
    ],
    defaultAccept: "application/ld+json",
    supportsAccept: true,
  },
  {
    key: "ngsiShelters",
    group: "domain",
    method: "GET",
    path: "/ngsi-ld/v1/entities",
    displayPath: "/ngsi-ld/v1/entities?type=EmergencyShelter",
    fixedQuery: { type: "EmergencyShelter" },
    title: "Điểm sơ tán (EmergencyShelter)",
    description:
      "Truy vấn danh sách điểm sơ tán mở dưới dạng thực thể NGSI-LD EmergencyShelter (đã ẩn số điện thoại cá nhân, giữ vị trí GeoProperty và sức chứa).",
    params: [
      {
        name: "options",
        where: "query",
        desc: "Truyền keyValues để nhận dạng rút gọn",
        defaultValue: "keyValues",
        presets: ["", "keyValues"],
      },
      {
        name: "limit",
        where: "query",
        desc: "Số thực thể tối đa",
        defaultValue: "5",
        presets: ["2", "5", "10"],
      },
    ],
    defaultAccept: "application/ld+json",
    supportsAccept: true,
  },
];

export const ALL_SOS_NGSI_ENDPOINTS: SosNgsiEndpoint[] = [
  ...SOS_CORE_ENDPOINTS,
  ...SOS_DOMAIN_ENDPOINTS,
];

export const SOS_ENDPOINT_BY_KEY: Record<SosEndpointKey, SosNgsiEndpoint> = Object.fromEntries(
  ALL_SOS_NGSI_ENDPOINTS.map((ep) => [ep.key, ep])
) as Record<SosEndpointKey, SosNgsiEndpoint>;

export function getDefaultSosInput(endpoint: SosNgsiEndpoint): SosTestInput {
  const params: Record<string, string> = {};
  for (const p of endpoint.params ?? []) {
    params[p.name] = p.defaultValue ?? "";
  }
  return {
    params,
    accept: endpoint.defaultAccept,
  };
}

export function encodePathSegment(value: string): string {
  return encodeURIComponent(value.trim()).replace(/%3A/gi, ":");
}

export function isAllowedSosTestPath(path: string): boolean {
  const trimmed = path.trim();
  if (!trimmed) return false;
  if (/^[a-zA-Z][a-zA-Z0-9+.-]*:/.test(trimmed) || trimmed.startsWith("//")) return false;
  if (trimmed.includes("..")) return false;
  const pathOnly = trimmed.split("?")[0].split("#")[0];
  return (
    pathOnly.startsWith("/v1/public/ngsi-ld/v1/") ||
    pathOnly === "/v1/ai/status" ||
    pathOnly === "/v1/ai/chat"
  );
}

export function buildSosEndpointRequest(
  endpoint: SosNgsiEndpoint,
  input: SosTestInput,
  runtimeBase = getRuntimeSosPublicBase()
) {
  const missingPathParams: string[] = [];
  let resolvedPath = endpoint.path;

  for (const param of endpoint.params ?? []) {
    if (param.where === "path") {
      const val = (input.params[param.name] ?? "").trim();
      if (!val) {
        missingPathParams.push(param.name);
      } else {
        resolvedPath = resolvedPath.replace(`{${param.name}}`, encodePathSegment(val));
      }
    }
  }

  const search = new URLSearchParams();
  const fixedKeys = new Set<string>();
  if (endpoint.fixedQuery) {
    for (const [k, v] of Object.entries(endpoint.fixedQuery)) {
      search.set(k, v);
      fixedKeys.add(k);
    }
  }
  for (const param of endpoint.params ?? []) {
    if (param.where === "query" && !fixedKeys.has(param.name)) {
      const val = (input.params[param.name] ?? "").trim();
      if (val !== "") search.set(param.name, val);
    }
  }

  const queryString = search.toString().replace(/%3A/gi, ":");
  const suffix = `${resolvedPath}${queryString ? `?${queryString}` : ""}`;
  const cleanRuntimeBase = runtimeBase.replace(/\/+$/, "");
  const runtimeUrl = `${cleanRuntimeBase}${suffix}`;
  const displayUrl = `${PUBLIC_SOS_API_BASE_URL}${suffix}`;

  const headers: Record<string, string> = {};
  if (input.accept.trim()) {
    headers.Accept = input.accept.trim();
  }
  const headerFlags = Object.entries(headers)
    .map(([k, v]) => ` -H "${k}: ${v}"`)
    .join("");
  const curl = `curl${headerFlags} "${displayUrl}"`;

  return {
    runtimeUrl,
    displayUrl,
    method: "GET" as const,
    headers,
    curl,
    missingPathParams,
  };
}

function getHeaderCI(headers: Record<string, string>, name: string): string {
  const lower = name.toLowerCase();
  for (const [k, v] of Object.entries(headers)) {
    if (k.toLowerCase() === lower) return v;
  }
  return "";
}

function findContextUrls(value: unknown): string[] {
  const items = Array.isArray(value) ? value : value && typeof value === "object" ? [value] : [];
  const urls: string[] = [];
  for (const item of items) {
    if (!item || typeof item !== "object") continue;
    const ctx = (item as Record<string, unknown>)["@context"];
    if (typeof ctx === "string") urls.push(ctx);
    else if (Array.isArray(ctx)) {
      for (const entry of ctx) if (typeof entry === "string") urls.push(entry);
    }
  }
  return urls;
}

export function validateSosApiResponse(
  endpoint: SosNgsiEndpoint,
  status: number,
  headers: Record<string, string>,
  parsedBody: unknown
): SosValidationCheck[] {
  const checks: SosValidationCheck[] = [];

  if (status >= 200 && status < 300) {
    checks.push({ id: "http", passed: true, detail: `HTTP ${status} OK` });
  } else {
    checks.push({ id: "http", passed: false, detail: `HTTP ${status || "ERROR"}` });
    return checks;
  }

  const xData = getHeaderCI(headers, "x-data-license");
  const xLds = getHeaderCI(headers, "x-lds-license");
  const link = getHeaderCI(headers, "link");
  const hasLicenseHeader = xData.includes("PDDL-1.0") || xLds.includes("PDDL-1.0");
  const hasLinkLicense =
    link.toLowerCase().includes('rel="license"') &&
    link.toLowerCase().includes("opendatacommons.org/licenses/pddl/1.0");

  checks.push({
    id: "pddl",
    passed: hasLicenseHeader && hasLinkLicense,
    detail:
      hasLicenseHeader && hasLinkLicense
        ? 'PDDL-1.0 headers + Link rel="license" OK'
        : `Missing PDDL-1.0 header or Link rel="license"`,
  });

  const contextUrls = findContextUrls(parsedBody);
  const hasHtmlLicense = contextUrls.some(
    (u) => u.includes("creativecommons.org") || u.includes("opendatacommons.org")
  );
  let shapeOk = false;
  if (endpoint.key === "ngsiTypes") {
    shapeOk =
      Boolean(parsedBody) &&
      typeof parsedBody === "object" &&
      !Array.isArray(parsedBody) &&
      (parsedBody as Record<string, unknown>).type === "EntityTypeList";
  } else if (endpoint.key === "ngsiAttributes") {
    shapeOk =
      Boolean(parsedBody) &&
      typeof parsedBody === "object" &&
      !Array.isArray(parsedBody) &&
      (parsedBody as Record<string, unknown>).type === "AttributeList";
  } else if (Array.isArray(parsedBody)) {
    shapeOk =
      parsedBody.length === 0 ||
      parsedBody.every(
        (item) =>
          Boolean(item) &&
          typeof item === "object" &&
          typeof (item as Record<string, unknown>).id === "string" &&
          "type" in (item as Record<string, unknown>)
      );
  } else if (parsedBody && typeof parsedBody === "object") {
    const obj = parsedBody as Record<string, unknown>;
    shapeOk = typeof obj.id === "string" && "type" in obj;
  }

  checks.push({
    id: "jsonld",
    passed: shapeOk && !hasHtmlLicense,
    detail: hasHtmlLicense
      ? "Invalid HTML license URL inside @context"
      : shapeOk
        ? "NGSI-LD structure & @context valid"
        : "Unexpected NGSI-LD payload shape",
  });

  return checks;
}

const INSPECTED_HEADER_NAMES = [
  "content-type",
  "x-data-license",
  "x-lds-license",
  "link",
  "ngsild-results-count",
  "x-total-count",
] as const;

export async function executeSosPublicApiTest(
  endpoint: SosNgsiEndpoint,
  input: SosTestInput,
  fetchImpl: typeof fetch = fetch,
  runtimeBase = getRuntimeSosPublicBase()
): Promise<SosTestExecutionResult> {
  const built = buildSosEndpointRequest(endpoint, input, runtimeBase);
  const timestamp = new Date().toISOString();

  if (built.missingPathParams.length > 0) {
    return {
      endpointKey: endpoint.key,
      method: "GET",
      requestUrl: built.runtimeUrl,
      displayUrl: built.displayUrl,
      status: 0,
      statusText: "Validation Error",
      ok: false,
      durationMs: 0,
      headers: {},
      rawBody: "",
      parsedBody: null,
      error: `Thiếu tham số bắt buộc: ${built.missingPathParams.join(", ")}`,
      checks: [{ id: "http", passed: false, detail: `Missing ${built.missingPathParams.join(", ")}` }],
      timestamp,
    };
  }

  const checkPath = built.runtimeUrl.startsWith("http")
    ? new URL(built.runtimeUrl).pathname
    : built.runtimeUrl;
  if (!isAllowedSosTestPath(checkPath)) {
    return {
      endpointKey: endpoint.key,
      method: "GET",
      requestUrl: built.runtimeUrl,
      displayUrl: built.displayUrl,
      status: 0,
      statusText: "Blocked",
      ok: false,
      durationMs: 0,
      headers: {},
      rawBody: "",
      parsedBody: null,
      error: "Chỉ cho phép gọi các endpoint công khai chuẩn NGSI-LD (/v1/public/ngsi-ld/v1/*).",
      checks: [{ id: "http", passed: false, detail: "Disallowed scope" }],
      timestamp,
    };
  }

  const start = typeof performance !== "undefined" ? performance.now() : Date.now();
  try {
    const response = await fetchImpl(built.runtimeUrl, {
      method: "GET",
      headers: built.headers,
    });
    const end = typeof performance !== "undefined" ? performance.now() : Date.now();
    const durationMs = Math.max(1, Math.round(end - start));

    const capturedHeaders: Record<string, string> = {};
    for (const h of INSPECTED_HEADER_NAMES) {
      const val = response.headers.get(h);
      if (val) capturedHeaders[h] = val;
    }

    const rawBody = await response.text();
    let parsedBody: unknown = null;
    if (rawBody.trim()) {
      try {
        parsedBody = JSON.parse(rawBody);
      } catch {
        parsedBody = null;
      }
    }

    return {
      endpointKey: endpoint.key,
      method: "GET",
      requestUrl: built.runtimeUrl,
      displayUrl: built.displayUrl,
      status: response.status,
      statusText: response.statusText,
      ok: response.ok,
      durationMs,
      headers: capturedHeaders,
      rawBody: parsedBody !== null ? JSON.stringify(parsedBody, null, 2) : rawBody,
      parsedBody,
      checks: validateSosApiResponse(endpoint, response.status, capturedHeaders, parsedBody),
      timestamp,
    };
  } catch (err) {
    const end = typeof performance !== "undefined" ? performance.now() : Date.now();
    const msg = err instanceof Error ? err.message : "Network error";
    return {
      endpointKey: endpoint.key,
      method: "GET",
      requestUrl: built.runtimeUrl,
      displayUrl: built.displayUrl,
      status: 0,
      statusText: "Network Error",
      ok: false,
      durationMs: Math.max(1, Math.round(end - start)),
      headers: {},
      rawBody: "",
      parsedBody: null,
      error: msg,
      checks: [{ id: "http", passed: false, detail: msg }],
      timestamp,
    };
  }
}

export const SOS_SMOKE_TEST_CASES: Array<{
  endpointKey: SosEndpointKey;
  params?: Record<string, string>;
  accept?: string;
}> = [
  { endpointKey: "ngsiTypes", accept: "application/ld+json" },
  { endpointKey: "ngsiAttributes", accept: "application/ld+json" },
  { endpointKey: "ngsiHazards", params: { hours: "72", options: "keyValues", limit: "2" }, accept: "application/ld+json" },
  { endpointKey: "ngsiEvents", params: { options: "keyValues", limit: "2" }, accept: "application/ld+json" },
  { endpointKey: "ngsiShelters", params: { options: "keyValues", limit: "2" }, accept: "application/ld+json" },
];

export function extractSosAgentCallSpec(text: string): SosAgentSuggestion | null {
  const blockMatch = text.match(/```api_call\s*\n([\s\S]*?)```/i);
  if (blockMatch) {
    try {
      const obj = JSON.parse(blockMatch[1].trim()) as Record<string, unknown>;
      const key = typeof obj.endpointKey === "string" ? obj.endpointKey.trim() : "";
      if (key && key in SOS_ENDPOINT_BY_KEY) {
        const params: Record<string, string> = {};
        if (obj.params && typeof obj.params === "object" && !Array.isArray(obj.params)) {
          for (const [k, v] of Object.entries(obj.params as Record<string, unknown>)) {
            if (typeof v === "string" || typeof v === "number" || typeof v === "boolean") {
              params[k] = String(v);
            }
          }
        }
        return {
          endpointKey: key as SosEndpointKey,
          params,
          accept:
            obj.accept === "application/json" || obj.accept === "application/ld+json"
              ? obj.accept
              : undefined,
        };
      }
    } catch {
      // Ignore malformed block
    }
  }

  const lower = text.toLowerCase();
  if (lower.includes("type=hazardalert") || lower.includes("hazardalert")) {
    return { endpointKey: "ngsiHazards" };
  }
  if (lower.includes("type=emergencyevent") || lower.includes("emergencyevent")) {
    return { endpointKey: "ngsiEvents" };
  }
  if (lower.includes("type=emergencyshelter") || lower.includes("shelter")) {
    return { endpointKey: "ngsiShelters" };
  }
  if (lower.includes("/ngsi-ld/v1/attributes")) return { endpointKey: "ngsiAttributes" };
  if (lower.includes("/ngsi-ld/v1/types")) return { endpointKey: "ngsiTypes" };
  if (lower.includes("/ngsi-ld/v1/entities/")) return { endpointKey: "ngsiEntity" };
  if (lower.includes("/ngsi-ld/v1/entities")) return { endpointKey: "ngsiEntities" };

  return null;
}

export function stripApiCallBlock(text: string): string {
  return text.replace(/```api_call\s*\n[\s\S]*?```/gi, "").trim();
}

export function buildSosFallbackSuggestion(
  prompt: string,
  mode: "call" | "test",
  lastRun?: SosTestExecutionResult | null
): { text: string; suggestion?: SosAgentSuggestion } {
  const lower = prompt.toLowerCase();
  if (
    mode === "test" &&
    lastRun &&
    (lower.includes("phân tích") || lower.includes("kiểm tra") || lower.includes("gần nhất") || lower.includes("analyze"))
  ) {
    const checkSummary = lastRun.checks
      .map((c) => `${c.passed ? "✅" : "❌"} ${c.id.toUpperCase()}: ${c.detail}`)
      .join("\n");
    return {
      text: `Kết quả chạy thử gần nhất (${lastRun.displayUrl}): HTTP ${lastRun.status} trong ${lastRun.durationMs} ms.\n\n${checkSummary}`,
      suggestion: {
        endpointKey: lastRun.endpointKey,
        params: { options: "keyValues" },
        accept: "application/ld+json",
      },
    };
  }

  if (lower.includes("404") || lower.includes("lỗi") || lower.includes("không tồn tại")) {
    return {
      text: "Để kiểm thử phản hồi lỗi 404 RFC 7807 (application/problem+json), hãy gọi GET /ngsi-ld/v1/entities/{entityId} với một URN không tồn tại.",
      suggestion: {
        endpointKey: "ngsiEntity",
        params: { entityId: "urn:ngsi-ld:HazardAlert:khong-ton-tai-404" },
        accept: "application/ld+json",
      },
    };
  }

  if (lower.includes("sơ tán") || lower.includes("shelter") || lower.includes("trú ẩn")) {
    return {
      text: "Dùng GET /ngsi-ld/v1/entities?type=EmergencyShelter&options=keyValues để lấy danh sách điểm sơ tán mở kèm tọa độ GeoProperty.",
      suggestion: {
        endpointKey: "ngsiShelters",
        params: { options: "keyValues", limit: "5" },
        accept: "application/ld+json",
      },
    };
  }

  if (lower.includes("sự kiện") || lower.includes("event") || lower.includes("khẩn cấp")) {
    return {
      text: "Dùng GET /ngsi-ld/v1/entities?type=EmergencyEvent&options=keyValues để lấy các sự kiện khẩn cấp công khai chuẩn NGSI-LD.",
      suggestion: {
        endpointKey: "ngsiEvents",
        params: { options: "keyValues", limit: "5" },
        accept: "application/ld+json",
      },
    };
  }

  if (lower.includes("type")) {
    return {
      text: "Dùng GET /ngsi-ld/v1/types để xem EntityTypeList (EmergencyEvent, HazardAlert, EmergencyShelter).",
      suggestion: { endpointKey: "ngsiTypes", accept: "application/ld+json" },
    };
  }

  return {
    text: "Bạn có thể truy vấn cảnh báo thiên tai mới nhất qua GET /ngsi-ld/v1/entities?type=HazardAlert&hours=72&options=keyValues.",
    suggestion: {
      endpointKey: "ngsiHazards",
      params: { hours: "72", options: "keyValues", limit: "5" },
      accept: "application/ld+json",
    },
  };
}
