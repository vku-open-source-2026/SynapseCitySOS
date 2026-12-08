// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 VKU.VIC
import { useProductCopy } from "../lib/product-copy";
import { useMemo, useState } from "react";
import {
  Check,
  CheckCircle2,
  Code,
  Copy,
  Database,
  ExternalLink,
  Loader2,
  Play,
  RotateCcw,
  ShieldAlert,
  Terminal,
  XCircle,
} from "lucide-react";
import Header from "../components/Header";
import Footer from "../components/Footer";
import { SosApiTestChatbotPopup } from "../components/SosApiDocsAgent";
import {
  ALL_SOS_NGSI_ENDPOINTS,
  buildSosEndpointRequest,
  executeSosPublicApiTest,
  getDefaultSosInput,
  PUBLIC_SOS_API_BASE_URL,
  SOS_CORE_ENDPOINTS,
  SOS_DOMAIN_ENDPOINTS,
  SOS_ENDPOINT_BY_KEY,
  type SosAgentSuggestion,
  type SosEndpointKey,
  type SosNgsiEndpoint,
  type SosTestExecutionResult,
  type SosTestInput,
} from "../lib/sosNgsiCatalog";

const PDDL_LICENSE_URL = "https://opendatacommons.org/licenses/pddl/1.0/";

const CAP_SCHEMA_PATH = "/v1/public/ngsi-ld/v1/cap-alert.schema.json";

const PDDL_HEADERS_SAMPLE = `HTTP/1.1 200 OK
Content-Type: application/ld+json; charset=utf-8
X-Data-License: PDDL-1.0
X-LDS-License: PDDL-1.0
Link: <${PDDL_LICENSE_URL}>; rel="license", <https://sos.synapsecity.sbs/v1/public/ngsi-ld/v1/sos-context.jsonld>; rel="http://www.w3.org/ns/json-ld#context"; type="application/ld+json", <https://sos.synapsecity.sbs${CAP_SCHEMA_PATH}>; rel="describedby"; type="application/schema+json"
NGSILD-Results-Count: 1`;

const PYTHON_NGSI_SAMPLE = `import requests
from ngsildclient import Entity
from pyld import jsonld

r = requests.get(
    "${PUBLIC_SOS_API_BASE_URL}/ngsi-ld/v1/entities",
    params={"type": "HazardAlert", "limit": 5},
    headers={"Accept": "application/ld+json"},
    timeout=10,
)
print("License:", r.headers.get("X-Data-License"))  # PDDL-1.0
entities = [Entity.from_dict(e) for e in r.json()]
if entities:
    expanded = jsonld.expand(r.json()[0])`;

function CopyButton({ text, light = false }: { text: string; light?: boolean }) {
  const uiCopy = useProductCopy();
  const [copied, setCopied] = useState(false);

  const handleCopy = async () => {
    try {
      await navigator.clipboard.writeText(text);
      setCopied(true);
      setTimeout(() => setCopied(false), 1800);
    } catch {
      // Clipboard may be unavailable
    }
  };

  return (
    <button
      type="button"
      onClick={handleCopy}
      className={`inline-flex shrink-0 items-center gap-1.5 rounded-md px-2.5 py-1 text-xs font-medium transition-colors ${
        light
          ? "border border-slate-200 text-slate-600 hover:bg-slate-50"
          : "bg-slate-700 text-slate-200 hover:bg-slate-600"
      }`}
      title={uiCopy("Sao chép vào clipboard")}
    >
      {copied ? <Check size={14} className="text-emerald-500" /> : <Copy size={14} />}
      {copied ? uiCopy("Đã copy") : uiCopy("Copy")}
    </button>
  );
}

interface SosEndpointCardProps {
  endpoint: SosNgsiEndpoint;
  isOpen: boolean;
  input: SosTestInput;
  result?: SosTestExecutionResult;
  isLoading: boolean;
  onToggle: () => void;
  onInputChange: (next: SosTestInput) => void;
  onResetSample: () => void;
  onRunTest: () => void;
  onAskTestAgent: (result: SosTestExecutionResult) => void;
}

function SosEndpointCard({
  endpoint,
  isOpen,
  input,
  result,
  isLoading,
  onToggle,
  onInputChange,
  onResetSample,
  onRunTest,
  onAskTestAgent,
}: SosEndpointCardProps) {
  const uiCopy = useProductCopy();
  const built = useMemo(() => buildSosEndpointRequest(endpoint, input), [endpoint, input]);
  const canOpen = built.missingPathParams.length === 0;

  const updateParam = (name: string, value: string) => {
    onInputChange({
      ...input,
      params: { ...input.params, [name]: value },
    });
  };

  return (
    <article
      id={`ep-${endpoint.key}`}
      className="scroll-mt-24 overflow-hidden rounded-2xl border border-slate-200 bg-white p-6"
    >
      <div className="flex flex-wrap items-center gap-2">
        <span className="rounded bg-emerald-100 px-2.5 py-0.5 font-mono text-xs font-bold text-emerald-700">
          {endpoint.method}
        </span>
        <code className="font-mono text-sm font-semibold break-all text-slate-800">
          {endpoint.displayPath ?? endpoint.path}
        </code>
        <span className="ml-auto flex flex-wrap items-center gap-2">
          <button
            type="button"
            onClick={onToggle}
            className={`inline-flex items-center gap-1.5 rounded-lg px-3.5 py-1.5 text-xs font-semibold transition ${
              isOpen
                ? "bg-slate-900 text-white"
                : "bg-gradient-to-r from-red-600 to-orange-500 text-white hover:shadow-md"
            }`}
          >
            <Play size={13} />
            {isOpen ? uiCopy("Ẩn trình test") : uiCopy("Test API")}
          </button>
          <CopyButton text={built.displayUrl} light />
          {canOpen && (
            <a
              href={built.displayUrl}
              target="_blank"
              rel="noopener noreferrer"
              className="inline-flex items-center gap-1 rounded-md border border-red-200 px-2.5 py-1 text-xs font-medium text-red-700 hover:bg-red-50"
            >
              {uiCopy("Mở")}{" "} <ExternalLink size={12} />
            </a>
          )}
        </span>
      </div>

      <h3 className="mt-3 text-lg font-semibold text-slate-900">{uiCopy(endpoint.title)}</h3>
      <p className="mt-1 text-sm text-slate-600">{uiCopy(endpoint.description)}</p>

      {endpoint.params && endpoint.params.length > 0 && (
        <div className="mt-4 overflow-hidden rounded-xl border border-slate-200">
          <p className="bg-slate-50 px-4 py-2 text-xs font-semibold tracking-wide text-slate-500 uppercase">
            {uiCopy("Tham số")}
          </p>
          <dl className="divide-y divide-slate-200">
            {endpoint.params.map((p) => (
              <div key={p.name} className="grid gap-1 px-4 py-2.5 text-sm sm:grid-cols-[10rem_1fr]">
                <dt className="font-mono text-slate-900">
                  {p.name} <span className="ml-1 font-sans text-xs text-slate-400">{p.where}</span>
                </dt>
                <dd className="text-slate-600">{p.desc}</dd>
              </div>
            ))}
          </dl>
        </div>
      )}

      {isOpen && (
        <div className="mt-4 rounded-xl border border-red-200 bg-red-50/40 p-4">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <span className="text-xs font-semibold tracking-wide text-red-900 uppercase">
              {uiCopy("Input kiểm thử NGSI-LD (có thể chỉnh sửa)")}
            </span>
            <div className="flex flex-wrap items-center gap-2">
              <button
                type="button"
                onClick={onResetSample}
                className="inline-flex items-center gap-1.5 rounded-lg border border-slate-300 bg-white px-2.5 py-1 text-xs font-medium text-slate-700 hover:bg-slate-50"
              >
                <RotateCcw size={12} />
                {uiCopy("Input mẫu")}
              </button>
              <button
                type="button"
                onClick={onRunTest}
                disabled={isLoading || built.missingPathParams.length > 0}
                className="inline-flex items-center gap-1.5 rounded-lg bg-emerald-600 px-3.5 py-1.5 text-xs font-semibold text-white transition hover:bg-emerald-500 disabled:opacity-50"
              >
                {isLoading ? <Loader2 size={13} className="animate-spin" /> : <Play size={13} />}
                {isLoading ? uiCopy("Đang gọi API...") : uiCopy("Chạy Test API")}
              </button>
            </div>
          </div>

          {endpoint.params && endpoint.params.length > 0 && (
            <div className="mt-3 grid gap-3 sm:grid-cols-2">
              {endpoint.params.map((p) => (
                <div key={p.name} className="space-y-1">
                  <label className="flex items-center justify-between text-xs font-medium text-slate-700">
                    <span className="font-mono font-semibold">
                      {p.name}
                      {p.where === "path" && <span className="ml-1 text-rose-500">*</span>}
                    </span>
                    <span className="text-[11px] text-slate-400">
                      {p.where === "path" ? uiCopy("Path param") : uiCopy("Query param")}
                    </span>
                  </label>
                  <input
                    type="text"
                    value={input.params[p.name] ?? ""}
                    onChange={(e) => updateParam(p.name, e.target.value)}
                    placeholder={p.placeholder ?? p.defaultValue ?? ""}
                    className="w-full rounded-lg border border-slate-300 bg-white px-3 py-1.5 font-mono text-xs text-slate-900 focus:border-red-500 focus:ring-2 focus:ring-red-500/20 focus:outline-none"
                  />
                  {p.presets && p.presets.length > 0 && (
                    <div className="flex flex-wrap items-center gap-1 pt-0.5">
                      <span className="text-[10px] text-slate-400">{uiCopy("Gợi ý:")}</span>
                      {p.presets.map((preset) => (
                        <button
                          key={preset || "empty"}
                          type="button"
                          onClick={() => updateParam(p.name, preset)}
                          className={`rounded px-1.5 py-0.5 font-mono text-[10px] transition ${
                            (input.params[p.name] ?? "") === preset
                              ? "bg-red-600 text-white"
                              : "bg-white text-slate-600 ring-1 ring-slate-200 hover:bg-red-50"
                          }`}
                        >
                          {preset === "" ? uiCopy("(default)") : preset}
                        </button>
                      ))}
                    </div>
                  )}
                </div>
              ))}
            </div>
          )}

          {endpoint.supportsAccept && (
            <div className="mt-3">
              <label className="mb-1 block text-xs font-medium text-slate-700">{uiCopy("Accept header")}</label>
              <div className="flex flex-wrap gap-2">
                {["application/ld+json", "application/json"].map((mime) => (
                  <button
                    key={mime}
                    type="button"
                    onClick={() => onInputChange({ ...input, accept: mime })}
                    className={`rounded-lg border px-3 py-1 font-mono text-xs transition ${
                      input.accept === mime
                        ? "border-red-600 bg-red-600 text-white"
                        : "border-slate-300 bg-white text-slate-700 hover:bg-slate-50"
                    }`}
                  >
                    {mime}
                  </button>
                ))}
              </div>
            </div>
          )}

          <div className="mt-3 rounded-lg border border-slate-200 bg-white px-3 py-2">
            <span className="mr-2 text-[11px] font-semibold text-slate-400 uppercase">{uiCopy("URL thực thi:")}</span>
            <code className="font-mono text-xs break-all text-slate-800">
              GET {built.displayUrl}
            </code>
          </div>

          {result && (
            <div className="mt-4 overflow-hidden rounded-xl border border-slate-200 bg-white">
              <div className="flex flex-wrap items-center justify-between gap-2 border-b border-slate-200 bg-slate-50 px-4 py-2.5">
                <div className="flex flex-wrap items-center gap-2">
                  <span className="text-xs font-semibold text-slate-700">{uiCopy("Kết quả phản hồi")}</span>
                  <span
                    className={`rounded-md px-2 py-0.5 font-mono text-xs font-bold ${
                      result.ok ? "bg-emerald-100 text-emerald-800" : "bg-rose-100 text-rose-800"
                    }`}
                  >
                    HTTP {result.status || "ERR"} {result.statusText}
                  </span>
                  <span className="font-mono text-xs text-slate-500">{result.durationMs} {" "}{uiCopy("ms")}</span>
                </div>
                <button
                  type="button"
                  onClick={() => onAskTestAgent(result)}
                  className="inline-flex items-center gap-1.5 rounded-lg border border-slate-300 bg-white px-2.5 py-1 text-xs font-semibold text-slate-700 hover:bg-slate-100"
                >
                  <Terminal size={13} />
                  {uiCopy("Nhờ Test Agent kiểm tra")}
                </button>
              </div>

              {result.checks.length > 0 && (
                <div className="flex flex-wrap gap-2 border-b border-slate-200 px-4 py-2.5">
                  {result.checks.map((chk) => (
                    <span
                      key={chk.id}
                      className={`inline-flex items-center gap-1 rounded-full px-2.5 py-0.5 text-xs font-medium ${
                        chk.passed ? "bg-emerald-50 text-emerald-700" : "bg-rose-50 text-rose-700"
                      }`}
                    >
                      {chk.passed ? <CheckCircle2 size={12} /> : <XCircle size={12} />}
                      {chk.id.toUpperCase()}: {chk.detail}
                    </span>
                  ))}
                </div>
              )}

              {Object.keys(result.headers).length > 0 && (
                <div className="border-b border-slate-200 px-4 py-2.5">
                  <dl className="space-y-1 font-mono text-xs">
                    {Object.entries(result.headers).map(([k, v]) => (
                      <div key={k} className="flex flex-wrap gap-1.5">
                        <dt className="font-semibold text-slate-700">{k}:</dt>
                        <dd className="break-all text-slate-600">{v}</dd>
                      </div>
                    ))}
                  </dl>
                </div>
              )}

              <div className="relative bg-slate-900">
                <div className="flex items-center justify-between border-b border-slate-700 px-4 py-2">
                  <span className="text-xs text-slate-400">{uiCopy("Response body")}</span>
                  <CopyButton text={result.rawBody} />
                </div>
                <pre className="max-h-80 overflow-auto p-4 text-xs text-slate-200">
                  <code>{result.error && !result.rawBody ? result.error : result.rawBody || uiCopy("(empty)")}</code>
                </pre>
              </div>
            </div>
          )}
        </div>
      )}

      <div className="mt-4 overflow-hidden rounded-xl bg-slate-900">
        <div className="flex items-center justify-between border-b border-slate-700 px-4 py-2">
          <span className="text-xs text-slate-400">{uiCopy("shell")}</span>
          <CopyButton text={built.curl} />
        </div>
        <pre className="overflow-x-auto p-4 text-xs text-slate-200">
          <code>{built.curl}</code>
        </pre>
      </div>
    </article>
  );
}

export default function ApiDocsPage() {
  const uiCopy = useProductCopy();
  const [openTesters, setOpenTesters] = useState<Partial<Record<SosEndpointKey, boolean>>>({});
  const [inputByKey, setInputByKey] = useState<Record<SosEndpointKey, SosTestInput>>(() => {
    const init = {} as Record<SosEndpointKey, SosTestInput>;
    for (const ep of ALL_SOS_NGSI_ENDPOINTS) {
      init[ep.key] = getDefaultSosInput(ep);
    }
    return init;
  });
  const [resultByKey, setResultByKey] = useState<Partial<Record<SosEndpointKey, SosTestExecutionResult>>>({});
  const [loadingByKey, setLoadingByKey] = useState<Partial<Record<SosEndpointKey, boolean>>>({});
  const [lastTestRun, setLastTestRun] = useState<SosTestExecutionResult | null>(null);
  const [testPopupOpen, setTestPopupOpen] = useState(false);
  const [pendingPrompt, setPendingPrompt] = useState<{ id: number; text: string } | null>(null);

  const runTest = async (key: SosEndpointKey, override?: SosTestInput) => {
    const ep = SOS_ENDPOINT_BY_KEY[key];
    const current = override ?? inputByKey[key] ?? getDefaultSosInput(ep);
    setLoadingByKey((prev) => ({ ...prev, [key]: true }));
    const res = await executeSosPublicApiTest(ep, current);
    setLoadingByKey((prev) => ({ ...prev, [key]: false }));
    setResultByKey((prev) => ({ ...prev, [key]: res }));
    setLastTestRun(res);
  };

  const handleApplySuggestion = (suggestion: SosAgentSuggestion, autoRun: boolean) => {
    const ep = SOS_ENDPOINT_BY_KEY[suggestion.endpointKey];
    if (!ep) return;
    const defaults = getDefaultSosInput(ep);
    const merged: SosTestInput = {
      params: { ...defaults.params, ...(suggestion.params ?? {}) },
      accept: suggestion.accept ?? defaults.accept,
    };
    setInputByKey((prev) => ({ ...prev, [ep.key]: merged }));
    setOpenTesters((prev) => ({ ...prev, [ep.key]: true }));
    document.getElementById(`ep-${ep.key}`)?.scrollIntoView({ behavior: "smooth", block: "center" });
    if (autoRun) {
      void runTest(ep.key, merged);
    }
  };

  const handleAskTestAgent = (res: SosTestExecutionResult) => {
    setLastTestRun(res);
    setTestPopupOpen(true);
    setPendingPrompt({
      id: Date.now(),
      text: `Hãy kiểm tra và phân tích kết quả Test API NGSI-LD SOS gần nhất (${res.endpointKey}, HTTP ${res.status}).`,
    });
  };

  const navItems = [
    { id: "ngsi-core", icon: "🌐", label: "ETSI NGSI-LD v1 Core" },
    { id: "ngsi-domain", icon: "🚨", label: "Dữ liệu SOS mở (NGSI-LD)" },
    { id: "cap", icon: "🔔", label: "Schema cảnh báo CAP 1.2" },
    { id: "pddl", icon: "📜", label: "Giấy phép PDDL 1.0" },
    { id: "scope", icon: "🛡️", label: "Phạm vi dữ liệu mở" },
  ];

  const scrollToSection = (id: string) => {
    document.getElementById(id)?.scrollIntoView({ behavior: "smooth", block: "start" });
  };

  const renderGroup = (endpoints: SosNgsiEndpoint[]) => (
    <div className="space-y-4">
      {endpoints.map((ep) => (
        <SosEndpointCard
          key={ep.key}
          endpoint={ep}
          isOpen={Boolean(openTesters[ep.key])}
          input={inputByKey[ep.key] ?? getDefaultSosInput(ep)}
          result={resultByKey[ep.key]}
          isLoading={Boolean(loadingByKey[ep.key])}
          onToggle={() => setOpenTesters((prev) => ({ ...prev, [ep.key]: !prev[ep.key] }))}
          onInputChange={(next) => setInputByKey((prev) => ({ ...prev, [ep.key]: next }))}
          onResetSample={() =>
            setInputByKey((prev) => ({ ...prev, [ep.key]: getDefaultSosInput(ep) }))
          }
          onRunTest={() => void runTest(ep.key)}
          onAskTestAgent={handleAskTestAgent}
        />
      ))}
    </div>
  );

  return (
    <div className="min-h-screen bg-gradient-to-b from-slate-50 to-white">
      <Header />

      <aside className="fixed top-20 left-0 z-40 hidden h-[calc(100vh-5rem)] w-56 overflow-y-auto border-r border-slate-200 bg-white p-4 lg:block">
        <nav className="space-y-1">
          <h3 className="mb-3 px-3 text-xs font-semibold tracking-wider text-slate-400 uppercase">
            {uiCopy("Điều hướng")}
          </h3>
          {navItems.map((item) => (
            <button
              key={item.id}
              type="button"
              onClick={() => scrollToSection(item.id)}
              className="flex w-full items-center gap-3 rounded-lg px-3 py-2 text-left text-sm text-slate-700 transition-colors hover:bg-slate-100 hover:text-red-600"
            >
              <span>{item.icon}</span>
              <span>{uiCopy(item.label)}</span>
            </button>
          ))}
        </nav>
      </aside>

      <main className="pt-24 pb-16 lg:ml-56">
        <section className="mx-auto mb-12 max-w-6xl px-4">
          <div className="mb-8 text-center">
            <div className="mb-4 inline-flex items-center gap-2 rounded-full bg-red-100 px-4 py-2 text-sm font-medium text-red-700">
              <Database size={16} />
              {uiCopy("Dữ liệu mở khẩn cấp · ETSI NGSI-LD v1 · PDDL 1.0")}
            </div>
            <h1 className="mb-4 text-4xl font-bold text-slate-900 md:text-5xl">
              {uiCopy("SynapseCity SOS NGSI-LD Open API")}
            </h1>
            <p className="mx-auto max-w-2xl text-lg text-slate-600">
              {uiCopy("API dữ liệu mở của SynapseCity SOS cung cấp cảnh báo thiên tai (HazardAlert), sự kiện khẩn cấp (EmergencyEvent) và điểm sơ tán (EmergencyShelter) theo chuẩn ETSI NGSI-LD v1.")}
            </p>
          </div>

          <div className="grid gap-4 md:grid-cols-3">
            <div className="rounded-xl border border-slate-200 bg-white p-4">
              <p className="text-xs tracking-wide text-slate-500 uppercase">{uiCopy("NGSI-LD Base URL")}</p>
              <code className="mt-1 block font-mono text-sm break-all text-slate-800">
                {PUBLIC_SOS_API_BASE_URL}/ngsi-ld/v1
              </code>
            </div>
            <div className="rounded-xl border border-slate-200 bg-white p-4">
              <p className="text-xs tracking-wide text-slate-500 uppercase">{uiCopy("Entity Types")}</p>
              <code className="mt-1 block font-mono text-sm text-slate-800">
                {uiCopy("HazardAlert · EmergencyEvent · EmergencyShelter")}
              </code>
            </div>
            <div className="rounded-xl border border-slate-200 bg-white p-4">
              <p className="text-xs tracking-wide text-slate-500 uppercase">{uiCopy("Định dạng & Giấy phép")}</p>
              <p className="mt-1 text-sm text-slate-800">
                {uiCopy("ETSI NGSI-LD v1 (JSON-LD) · PDDL 1.0")}
              </p>
            </div>
          </div>
        </section>

        <section id="ngsi-core" className="mx-auto mb-14 max-w-6xl scroll-mt-24 px-4">
          <h2 className="mb-2 flex items-center gap-3 text-2xl font-bold text-slate-900">
            <Code size={26} className="text-red-600" />
            {uiCopy("ETSI NGSI-LD v1 Core")}
          </h2>
          <p className="mb-6 text-slate-500">
            {uiCopy("Khám phá kiểu thực thể, danh mục thuộc tính và truy vấn thực thể SOS theo URN chuẩn NGSI-LD.")}
          </p>
          {renderGroup(SOS_CORE_ENDPOINTS)}
        </section>

        <section id="ngsi-domain" className="mx-auto mb-14 max-w-6xl scroll-mt-24 px-4">
          <h2 className="mb-2 flex items-center gap-3 text-2xl font-bold text-slate-900">
            <Database size={26} className="text-red-600" />
            {uiCopy("Dữ liệu SOS mở (HazardAlert · EmergencyEvent · EmergencyShelter)")}
          </h2>
          <p className="mb-6 text-slate-500">
            {uiCopy("Dữ liệu cảnh báo thiên tai, sự kiện khẩn cấp công khai và điểm sơ tán sẵn sàng trong chuẩn JSON-LD / keyValues.")}
          </p>
          {renderGroup(SOS_DOMAIN_ENDPOINTS)}
        </section>

        <section id="cap" className="mx-auto mb-14 max-w-6xl scroll-mt-24 space-y-3 px-4">
          <h2 className="text-2xl font-bold text-slate-900">{uiCopy("Schema cảnh báo CAP 1.2")}</h2>
          <p className="text-slate-600">
            {uiCopy("Thực thể HazardAlert được chia sẻ qua NGSI-LD. Thuộc tính capAlert chứa thông điệp JSON theo mô hình CAP 1.2, gồm định danh, trạng thái, loại bản tin, thời gian và thông tin cảnh báo.")}
          </p>
          <p className="text-slate-600">
            {uiCopy("Đọc capAlert.json ở dạng chuẩn và capAlert ở dạng keyValues. Cảnh báo chuyển từ dữ liệu cũ mang trạng thái Draft. Mức độ, độ khẩn cấp và độ chắc chắn chưa được xác minh có giá trị Unknown.")}
          </p>
          <a className="inline-block text-sky-700 underline" href={CAP_SCHEMA_PATH}>
            {uiCopy("Mở JSON Schema của capAlert")}
          </a>
        </section>

        <section id="pddl" className="mx-auto mb-14 max-w-6xl scroll-mt-24 space-y-4 px-4">
          <h2 className="text-2xl font-bold text-slate-900">{uiCopy("Giấy phép dữ liệu mở PDDL 1.0 & Python Client")}</h2>
          <p className="text-slate-600">
            {uiCopy("ODC PDDL 1.0 áp dụng cho các quyền của SynapseCity SOS đối với các bộ dữ liệu mà dự án công bố dưới dạng dữ liệu mở. Nội dung từ bên thứ ba, bao gồm bản tin NCHMF và VNDMS, tuân theo điều khoản của nguồn cung cấp.")}
          </p>
          <a
            href={PDDL_LICENSE_URL}
            className="inline-block text-sky-700 underline"
            rel="license"
          >
            {uiCopy("Toàn văn giấy phép ODC PDDL 1.0")}
          </a>
          <p className="text-slate-600">
            {uiCopy("Phản hồi dữ liệu từ /v1/public/ngsi-ld/v1/* có header X-Data-License: PDDL-1.0 và Link rel=\"license\" tách riêng khỏi mảng @context JSON-LD.")}
          </p>
          <div className="overflow-hidden rounded-2xl bg-slate-900">
            <div className="flex items-center justify-between border-b border-slate-700 px-4 py-2">
              <span className="text-xs text-slate-400">{uiCopy("HTTP Response Headers")}</span>
              <CopyButton text={PDDL_HEADERS_SAMPLE} />
            </div>
            <pre className="overflow-x-auto p-4 text-xs text-slate-200">
              <code>{PDDL_HEADERS_SAMPLE}</code>
            </pre>
          </div>
          <div className="overflow-hidden rounded-2xl bg-slate-900">
            <div className="flex items-center justify-between border-b border-slate-700 px-4 py-2">
              <span className="text-xs text-slate-400">{uiCopy("Python (ngsildclient & PyLD)")}</span>
              <CopyButton text={PYTHON_NGSI_SAMPLE} />
            </div>
            <pre className="overflow-x-auto p-4 text-xs text-slate-200">
              <code>{PYTHON_NGSI_SAMPLE}</code>
            </pre>
          </div>
        </section>

        <section id="scope" className="mx-auto max-w-6xl scroll-mt-24 px-4">
          <div className="rounded-2xl border border-amber-200 bg-amber-50 p-6">
            <div className="flex items-center gap-2 text-amber-800">
              <ShieldAlert size={18} />
              <h2 className="font-semibold">{uiCopy("Chỉ xuất bản API đọc NGSI-LD cho dữ liệu mở Tầng 3")}</h2>
            </div>
            <p className="mt-2 text-sm leading-relaxed text-amber-900">
              {uiCopy("Các API vận hành khẩn cấp nội bộ (quản lý EOP, điều phối lực lượng, SITREP, AAR, phiên đăng nhập) thuộc phạm vi điều hành được bảo vệ bởi SynapseDX workspace và không mở qua tài liệu Open Data này. Mọi ứng dụng tích hợp dữ liệu mở Tầng 3 sử dụng duy nhất giao thức ETSI NGSI-LD v1.")}
            </p>
          </div>
        </section>
      </main>

      <div className="lg:ml-56">
        <Footer />
      </div>

      <SosApiTestChatbotPopup
        isOpen={testPopupOpen}
        onOpenChange={setTestPopupOpen}
        lastTestRun={lastTestRun}
        onClearLastTestRun={() => setLastTestRun(null)}
        onApplySuggestion={handleApplySuggestion}
        pendingPrompt={pendingPrompt}
      />
    </div>
  );
}
