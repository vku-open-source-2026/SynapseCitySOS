// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 VKU.VIC
import { describe, expect, it } from "vitest";
import {
  ALL_SOS_NGSI_ENDPOINTS,
  buildSosEndpointRequest,
  buildSosFallbackSuggestion,
  executeSosPublicApiTest,
  extractSosAgentCallSpec,
  getDefaultSosInput,
  isAllowedSosTestPath,
  SOS_ENDPOINT_BY_KEY,
  validateSosApiResponse,
} from "./sosNgsiCatalog";

describe("sosNgsiCatalog (NGSI-LD only)", () => {
  it("exposes strictly NGSI-LD v1 GET endpoints for SOS open data", () => {
    expect(ALL_SOS_NGSI_ENDPOINTS.length).toBe(7);
    for (const ep of ALL_SOS_NGSI_ENDPOINTS) {
      expect(ep.method).toBe("GET");
      expect(ep.path.startsWith("/ngsi-ld/v1/")).toBe(true);
      const req = buildSosEndpointRequest(ep, getDefaultSosInput(ep), "/v1/public");
      expect(req.missingPathParams).toEqual([]);
      expect(req.runtimeUrl.startsWith("/v1/public/ngsi-ld/v1/")).toBe(true);
      expect(req.runtimeUrl).not.toContain("??");
      expect(isAllowedSosTestPath(req.runtimeUrl)).toBe(true);
    }
  });

  it("restricts tester paths to /v1/public/ngsi-ld/v1/* and /v1/ai/*", () => {
    expect(isAllowedSosTestPath("/v1/public/ngsi-ld/v1/types")).toBe(true);
    expect(isAllowedSosTestPath("/v1/public/ngsi-ld/v1/entities?type=HazardAlert")).toBe(true);
    expect(isAllowedSosTestPath("/v1/hazards")).toBe(false);
    expect(isAllowedSosTestPath("/v1/emergency/public")).toBe(false);
    expect(isAllowedSosTestPath("/v1/emergency/dispatch")).toBe(false);
  });

  it("rejects empty entityId path param before network call", async () => {
    let called = false;
    const fakeFetch = (async () => {
      called = true;
      return new Response("{}");
    }) as typeof fetch;
    const res = await executeSosPublicApiTest(
      SOS_ENDPOINT_BY_KEY.ngsiEntity,
      { params: { entityId: "" }, accept: "application/ld+json" },
      fakeFetch,
      "/v1/public"
    );
    expect(called).toBe(false);
    expect(res.ok).toBe(false);
    expect(res.status).toBe(0);
  });

  it("validates PDDL-1.0 and JSON-LD @context compliance", () => {
    const checks = validateSosApiResponse(
      SOS_ENDPOINT_BY_KEY.ngsiHazards,
      200,
      {
        "content-type": "application/ld+json; charset=utf-8",
        "x-data-license": "PDDL-1.0",
        link: '<https://opendatacommons.org/licenses/pddl/1.0/>; rel="license"',
      },
      [
        {
          id: "urn:ngsi-ld:HazardAlert:hz-1",
          type: "HazardAlert",
          "@context": ["https://uri.etsi.org/ngsi-ld/v1/ngsi-ld-core-context-v1.9.jsonld"],
        },
      ]
    );
    expect(checks.every((c) => c.passed)).toBe(true);
  });

  it("extracts valid SOS api_call specs and computes deterministic fallback", () => {
    const parsed = extractSosAgentCallSpec(
      'Try this:\n```api_call\n{"endpointKey":"ngsiShelters","params":{"options":"keyValues"},"accept":"application/ld+json"}\n```'
    );
    expect(parsed).toEqual({
      endpointKey: "ngsiShelters",
      params: { options: "keyValues" },
      accept: "application/ld+json",
    });

    const fb = buildSosFallbackSuggestion("Lấy điểm sơ tán EmergencyShelter", "call");
    expect(fb.suggestion?.endpointKey).toBe("ngsiShelters");
  });
});
