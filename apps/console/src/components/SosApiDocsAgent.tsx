// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 VKU.VIC
import { useCallback, useEffect, useRef, useState } from "react";
import {
  Bot,
  CheckCircle2,
  FlaskConical,
  Loader2,
  Play,
  Send,
  Sparkles,
  Terminal,
  Wand2,
  X,
  XCircle,
} from "lucide-react";
import {
  ALL_SOS_NGSI_ENDPOINTS,
  buildSosEndpointRequest,
  buildSosFallbackSuggestion,
  executeSosPublicApiTest,
  extractSosAgentCallSpec,
  getDefaultSosInput,
  getRuntimeSosApiV1Base,
  PUBLIC_SOS_API_BASE_URL,
  SOS_ENDPOINT_BY_KEY,
  SOS_SMOKE_TEST_CASES,
  stripApiCallBlock,
  type SosAgentSuggestion,
  type SosTestExecutionResult,
} from "../lib/sosNgsiCatalog";

type AiStatus = "checking" | "ready" | "degraded" | "unavailable";

interface AgentMessage {
  id: string;
  role: "user" | "assistant";
  mode: "call" | "test";
  content: string;
  suggestion?: SosAgentSuggestion | null;
  usedFallback?: boolean;
  model?: string;
}

export interface SosApiDocsAgentProps {
  activeMode: "call" | "test";
  onModeChange: (mode: "call" | "test") => void;
  lastTestRun: SosTestExecutionResult | null;
  onClearLastTestRun: () => void;
  onApplySuggestion: (suggestion: SosAgentSuggestion, autoRun: boolean) => void;
  pendingPrompt?: { id: number; mode: "call" | "test"; text: string } | null;
}

const CALL_PROMPTS = [
  "Lấy danh sách cảnh báo thiên tai HazardAlert trong 72h qua",
  "Lấy danh sách điểm sơ tán EmergencyShelter dạng keyValues",
  "Lấy sự kiện khẩn cấp công khai chuẩn NGSI-LD (EmergencyEvent)",
  "Xem danh mục EntityTypeList và AttributeList NGSI-LD của SOS",
];

const TEST_PROMPTS = [
  "Kiểm tra tuân thủ NGSI-LD, JSON-LD @context và PDDL 1.0",
  "Tạo test case kiểm tra lỗi 404 RFC 7807 với URN không tồn tại",
  "Thử truy vấn EmergencyShelter với options=keyValues",
  "Phân tích kết quả Test API gần nhất của tôi",
];

function renderFormattedText(content: string) {
  const segments = content.split(/(```[\s\S]*?```)/g);
  return segments.map((segment, index) => {
    if (segment.startsWith("```")) {
      const match = segment.match(/```([\w-]*)\n?([\s\S]*?)```/);
      if (match) {
        return (
          <pre
            key={index}
            className="my-2 overflow-x-auto rounded-lg bg-slate-950 p-3 font-mono text-xs leading-relaxed text-slate-100 ring-1 ring-slate-800"
          >
            <code>{match[2].trim()}</code>
          </pre>
        );
      }
    }
    return (
      <div key={index} className="whitespace-pre-wrap text-sm leading-relaxed">
        {segment}
      </div>
    );
  });
}

export default function SosApiDocsAgent({
  activeMode,
  onModeChange,
  lastTestRun,
  onClearLastTestRun,
  onApplySuggestion,
  pendingPrompt,
}: SosApiDocsAgentProps) {
  const [aiStatus, setAiStatus] = useState<AiStatus>("checking");
  const [messages, setMessages] = useState<AgentMessage[]>([]);
  const [input, setInput] = useState("");
  const [isSending, setIsSending] = useState(false);

  const [suiteResults, setSuiteResults] = useState<SosTestExecutionResult[]>([]);
  const [isRunningSuite, setIsRunningSuite] = useState(false);

  const handledPromptIdRef = useRef<number | null>(null);
  const messagesEndRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    let cancelled = false;
    fetch(`${getRuntimeSosApiV1Base()}/ai/status`)
      .then(async (res) => {
        if (!res.ok) throw new Error(`HTTP ${res.status}`);
        const data = (await res.json()) as { status?: string };
        if (cancelled) return;
        const st = String(data.status || "").toLowerCase();
        setAiStatus(st === "ok" || st === "ready" ? "ready" : st === "degraded" ? "degraded" : "unavailable");
      })
      .catch(() => {
        if (!cancelled) setAiStatus("unavailable");
      });
    return () => {
      cancelled = true;
    };
  }, []);

  useEffect(() => {
    messagesEndRef.current?.scrollIntoView({ behavior: "smooth", block: "nearest" });
  }, [messages.length, isSending]);

  const sendPrompt = useCallback(
    async (promptText: string, modeOverride?: "call" | "test") => {
      const trimmed = promptText.trim();
      if (!trimmed || isSending) return;
      const mode = modeOverride ?? activeMode;

      setMessages((prev) => [
        ...prev,
        { id: `u-${Date.now()}`, role: "user", mode, content: trimmed },
      ]);
      setInput("");
      setIsSending(true);

      const catalogSummary = ALL_SOS_NGSI_ENDPOINTS.map((ep) => ({
        key: ep.key,
        method: ep.method,
        path: ep.displayPath ?? ep.path,
        fixedQuery: ep.fixedQuery,
        params: ep.params?.map((p) => `${p.name} (${p.where}, sample=${p.defaultValue ?? ""})`) ?? [],
      }));

      const latestSummary = lastTestRun
        ? {
            endpointKey: lastTestRun.endpointKey,
            url: lastTestRun.displayUrl,
            status: lastTestRun.status,
            durationMs: lastTestRun.durationMs,
            headers: lastTestRun.headers,
            checks: lastTestRun.checks,
            bodyPreview: lastRunPreview(lastTestRun.rawBody),
          }
        : null;

      const systemPrompt = [
        "You are the SynapseCitySOS Open Data NGSI-LD API Assistant.",
        "ALL open data on Tier-3 uses ETSI NGSI-LD v1 + ODC PDDL-1.0 exclusively.",
        `Mode: ${mode === "call" ? "Call API Helper" : "Test API Helper"}.`,
        `Base URL: ${PUBLIC_SOS_API_BASE_URL}`,
        `Endpoints: ${JSON.stringify(catalogSummary)}`,
        latestSummary ? `Latest Test Run: ${JSON.stringify(latestSummary)}` : "",
        suiteResults.length > 0
          ? `Smoke Suite Summary: ${JSON.stringify(
              suiteResults.map((r) => ({
                endpointKey: r.endpointKey,
                status: r.status,
                checks: r.checks,
              }))
            )}`
          : "",
        'When recommending an API call or test input, append ONE fenced ```api_call JSON block at the end: ```api_call\n{"endpointKey":"<key>","params":{"options":"keyValues"},"accept":"application/ld+json"}\n```',
      ]
        .filter(Boolean)
        .join("\n");

      const controller = new AbortController();
      const timer = window.setTimeout(() => controller.abort(), 25000);

      try {
        const res = await fetch(`${getRuntimeSosApiV1Base()}/ai/chat`, {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          signal: controller.signal,
          body: JSON.stringify({
            messages: [
              { role: "system", content: systemPrompt },
              { role: "user", content: trimmed },
            ],
            max_tokens: 700,
          }),
        });
        window.clearTimeout(timer);

        if (!res.ok) throw new Error(`HTTP ${res.status}`);
        const data = (await res.json()) as { content?: string; message?: string; model?: string };
        const rawReply = String(data.content || data.message || "").trim();
        if (!rawReply) throw new Error("Empty reply");

        const suggestion =
          extractSosAgentCallSpec(rawReply) ??
          buildSosFallbackSuggestion(trimmed, mode, lastTestRun).suggestion ??
          null;
        const cleanReply = stripApiCallBlock(rawReply);

        setMessages((prev) => [
          ...prev,
          {
            id: `a-${Date.now()}`,
            role: "assistant",
            mode,
            content: cleanReply || rawReply,
            suggestion,
            model: data.model,
          },
        ]);
      } catch {
        window.clearTimeout(timer);
        const fb = buildSosFallbackSuggestion(trimmed, mode, lastTestRun);
        setMessages((prev) => [
          ...prev,
          {
            id: `a-${Date.now()}`,
            role: "assistant",
            mode,
            content: fb.text,
            suggestion: fb.suggestion ?? null,
            usedFallback: true,
          },
        ]);
      } finally {
        setIsSending(false);
      }
    },
    [activeMode, isSending, lastTestRun, suiteResults]
  );

  useEffect(() => {
    if (!pendingPrompt) return;
    if (handledPromptIdRef.current === pendingPrompt.id) return;
    handledPromptIdRef.current = pendingPrompt.id;
    onModeChange(pendingPrompt.mode);
    void sendPrompt(pendingPrompt.text, pendingPrompt.mode);
  }, [pendingPrompt, onModeChange, sendPrompt]);

  const runSmokeSuite = async () => {
    if (isRunningSuite) return;
    onModeChange("test");
    setIsRunningSuite(true);
    setSuiteResults([]);

    const collected: SosTestExecutionResult[] = [];
    for (const tc of SOS_SMOKE_TEST_CASES) {
      const ep = SOS_ENDPOINT_BY_KEY[tc.endpointKey];
      if (!ep) continue;
      const base = getDefaultSosInput(ep);
      const result = await executeSosPublicApiTest(ep, {
        params: { ...base.params, ...(tc.params ?? {}) },
        accept: tc.accept ?? base.accept,
      });
      collected.push(result);
      setSuiteResults([...collected]);
    }
    setIsRunningSuite(false);
  };

  const visibleMessages = messages.filter((m) => m.mode === activeMode);
  const suitePassed = suiteResults.filter((r) => r.checks.every((c) => c.passed)).length;

  return (
    <section
      id="api-agent"
      className="max-w-6xl mx-auto px-4 mb-14 scroll-mt-24"
    >
      <div className="rounded-2xl border border-red-200 bg-white p-6 shadow-sm">
        <div className="flex flex-wrap items-start justify-between gap-3">
          <div>
            <span className="inline-flex items-center gap-1.5 rounded-full bg-red-100 px-3 py-1 text-xs font-semibold text-red-700">
              <Sparkles size={13} />
              AI Agent cho SOS NGSI-LD Open API
            </span>
            <h2 className="mt-2 text-2xl font-bold text-slate-900">
              Trợ lý AI hỗ trợ gọi & kiểm thử API NGSI-LD
            </h2>
            <p className="mt-1 text-sm text-slate-600">
              Hỏi cách truy vấn HazardAlert, EmergencyEvent, EmergencyShelter theo NGSI-LD, tự điền input vào form Test, hoặc chạy bộ kiểm thử PDDL 1.0 trực tiếp.
            </p>
          </div>
          <span
            className={`inline-flex items-center gap-1.5 rounded-full px-3 py-1 text-xs font-medium ${
              aiStatus === "ready"
                ? "bg-emerald-100 text-emerald-800"
                : aiStatus === "degraded"
                  ? "bg-amber-100 text-amber-800"
                  : "bg-slate-100 text-slate-700"
            }`}
          >
            <span className="h-2 w-2 rounded-full bg-current" />
            {aiStatus === "ready"
              ? "AI sẵn sàng"
              : aiStatus === "checking"
                ? "Đang kiểm tra AI…"
                : aiStatus === "degraded"
                  ? "AI phản hồi chậm"
                  : "Chế độ trợ lý cục bộ"}
          </span>
        </div>

        <div className="mt-5 flex flex-wrap items-center gap-2 border-b border-slate-200 pb-3">
          <button
            type="button"
            onClick={() => onModeChange("call")}
            className={`inline-flex items-center gap-2 rounded-xl px-4 py-2 text-sm font-semibold transition ${
              activeMode === "call"
                ? "bg-red-600 text-white shadow-sm"
                : "bg-slate-100 text-slate-700 hover:bg-slate-200"
            }`}
          >
            <Terminal size={15} />
            Agent hỗ trợ Call API
          </button>
          <button
            type="button"
            onClick={() => onModeChange("test")}
            className={`inline-flex items-center gap-2 rounded-xl px-4 py-2 text-sm font-semibold transition ${
              activeMode === "test"
                ? "bg-emerald-600 text-white shadow-sm"
                : "bg-slate-100 text-slate-700 hover:bg-slate-200"
            }`}
          >
            <FlaskConical size={15} />
            Agent hỗ trợ Test API
          </button>

          {activeMode === "test" && (
            <button
              type="button"
              onClick={runSmokeSuite}
              disabled={isRunningSuite}
              className="ml-auto inline-flex items-center gap-2 rounded-xl border border-emerald-300 bg-emerald-50 px-3.5 py-2 text-xs font-semibold text-emerald-800 transition hover:bg-emerald-100 disabled:opacity-50"
            >
              {isRunningSuite ? <Loader2 size={14} className="animate-spin" /> : <Play size={14} />}
              {isRunningSuite ? "Đang chạy kiểm thử..." : "Chạy bộ test NGSI-LD tự động (5 API)"}
            </button>
          )}
        </div>

        {lastTestRun && (
          <div className="mt-3 flex flex-wrap items-center justify-between gap-2 rounded-xl border border-slate-200 bg-slate-50 px-3 py-2 text-xs">
            <div className="flex flex-wrap items-center gap-2">
              <span className="font-semibold text-slate-600">Đang gắn kết quả test gần nhất:</span>
              <code className="font-mono text-red-700">
                GET {lastTestRun.displayUrl.replace(PUBLIC_SOS_API_BASE_URL, "")}
              </code>
              <span
                className={`rounded px-1.5 py-0.5 font-mono font-semibold ${
                  lastTestRun.ok ? "bg-emerald-100 text-emerald-800" : "bg-rose-100 text-rose-800"
                }`}
              >
                HTTP {lastTestRun.status || "ERR"} · {lastTestRun.durationMs}ms
              </span>
            </div>
            <button
              type="button"
              onClick={onClearLastTestRun}
              className="inline-flex items-center gap-1 text-slate-500 hover:text-slate-800"
            >
              <X size={13} />
              Bỏ gắn
            </button>
          </div>
        )}

        {activeMode === "test" && suiteResults.length > 0 && (
          <div className="mt-4 rounded-xl border border-slate-200 bg-slate-50 p-4">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <div className="flex items-center gap-2">
                <span className="text-sm font-semibold text-slate-900">
                  Kết quả bộ kiểm thử SOS NGSI-LD tự động
                </span>
                <span className="rounded-full bg-emerald-100 px-2.5 py-0.5 text-xs font-semibold text-emerald-800">
                  {suitePassed}/{suiteResults.length} Đạt
                </span>
              </div>
              {!isRunningSuite && (
                <button
                  type="button"
                  onClick={() =>
                    sendPrompt(
                      `Hãy phân tích kết quả bộ test NGSI-LD SOS vừa chạy (${suitePassed}/${suiteResults.length} đạt) và gợi ý kiểm thử tiếp theo.`,
                      "test"
                    )
                  }
                  disabled={isSending}
                  className="inline-flex items-center gap-1.5 rounded-lg bg-slate-900 px-3 py-1.5 text-xs font-medium text-white hover:bg-slate-800 disabled:opacity-50"
                >
                  <Bot size={13} />
                  Nhờ AI phân tích kết quả
                </button>
              )}
            </div>
            <div className="mt-3 grid gap-2 sm:grid-cols-2">
              {suiteResults.map((res) => {
                const ok = res.checks.every((c) => c.passed);
                return (
                  <div
                    key={res.endpointKey + res.timestamp}
                    className="flex items-start justify-between gap-2 rounded-lg border border-slate-200 bg-white p-3 text-xs"
                  >
                    <div className="min-w-0">
                      <div className="flex items-center gap-1.5">
                        {ok ? (
                          <CheckCircle2 size={14} className="shrink-0 text-emerald-500" />
                        ) : (
                          <XCircle size={14} className="shrink-0 text-rose-500" />
                        )}
                        <span className="truncate font-mono font-semibold text-slate-900">
                          {res.displayUrl.replace(PUBLIC_SOS_API_BASE_URL, "")}
                        </span>
                      </div>
                      <div className="mt-1.5 flex flex-wrap gap-1">
                        <span className="rounded bg-slate-100 px-1.5 py-0.5 font-mono text-[11px] text-slate-700">
                          HTTP {res.status} · {res.durationMs}ms
                        </span>
                        {res.checks
                          .filter((c) => c.id !== "http")
                          .map((c) => (
                            <span
                              key={c.id}
                              title={c.detail}
                              className={`rounded px-1.5 py-0.5 text-[11px] font-medium ${
                                c.passed ? "bg-emerald-50 text-emerald-700" : "bg-rose-50 text-rose-700"
                              }`}
                            >
                              {c.id === "pddl" ? "PDDL-1.0" : "JSON-LD"}
                            </span>
                          ))}
                      </div>
                    </div>
                    <button
                      type="button"
                      onClick={() => onApplySuggestion({ endpointKey: res.endpointKey }, true)}
                      className="shrink-0 rounded border border-slate-200 px-2 py-1 text-[11px] font-medium text-slate-600 hover:bg-slate-50"
                    >
                      Mở
                    </button>
                  </div>
                );
              })}
            </div>
          </div>
        )}

        <div className="mt-4 flex flex-wrap gap-2">
          {(activeMode === "call" ? CALL_PROMPTS : TEST_PROMPTS).map((q) => (
            <button
              key={q}
              type="button"
              disabled={isSending}
              onClick={() => sendPrompt(q)}
              className="rounded-full border border-slate-200 bg-slate-50 px-3 py-1.5 text-left text-xs font-medium text-slate-700 transition hover:border-red-300 hover:bg-red-50 hover:text-red-800 disabled:opacity-50"
            >
              {q}
            </button>
          ))}
        </div>

        {visibleMessages.length > 0 && (
          <div className="mt-4 max-h-96 space-y-3 overflow-y-auto rounded-xl border border-slate-200 bg-slate-50 p-4">
            {visibleMessages.map((msg) => {
              const ep = msg.suggestion ? SOS_ENDPOINT_BY_KEY[msg.suggestion.endpointKey] : undefined;
              const previewReq =
                ep && msg.suggestion
                  ? buildSosEndpointRequest(ep, {
                      params: {
                        ...getDefaultSosInput(ep).params,
                        ...(msg.suggestion.params ?? {}),
                      },
                      accept: msg.suggestion.accept ?? getDefaultSosInput(ep).accept,
                    })
                  : null;
              return (
                <div
                  key={msg.id}
                  className={`flex flex-col ${msg.role === "user" ? "items-end" : "items-start"}`}
                >
                  <div
                    className={`max-w-[92%] rounded-2xl px-4 py-3 ${
                      msg.role === "user"
                        ? "bg-red-600 text-white"
                        : "border border-slate-200 bg-white text-slate-800"
                    }`}
                  >
                    {msg.role === "assistant" && (
                      <div className="mb-1.5 flex items-center gap-2 text-xs text-slate-500">
                        <Bot size={13} className="text-red-500" />
                        <span className="font-semibold">
                          {msg.mode === "call" ? "Agent hỗ trợ Call API" : "Agent hỗ trợ Test API"}
                        </span>
                        {msg.model && (
                          <span className="rounded bg-slate-100 px-1.5 py-0.5 font-mono text-[10px]">
                            {msg.model}
                          </span>
                        )}
                      </div>
                    )}
                    {renderFormattedText(msg.content)}
                    {msg.usedFallback && (
                      <p className="mt-2 text-xs text-amber-600">
                        Đang dùng gợi ý cục bộ (AI tạm bận/giới hạn tần suất).
                      </p>
                    )}

                    {msg.suggestion && ep && previewReq && (
                      <div className="mt-3 rounded-xl border border-red-200 bg-red-50/70 p-3">
                        <div className="flex flex-wrap items-center gap-2">
                          <span className="rounded bg-red-600 px-1.5 py-0.5 font-mono text-[11px] font-bold text-white">
                            GET
                          </span>
                          <code className="min-w-0 flex-1 truncate font-mono text-xs text-slate-800">
                            {previewReq.displayUrl}
                          </code>
                        </div>
                        <div className="mt-2.5 flex flex-wrap gap-2">
                          <button
                            type="button"
                            onClick={() => onApplySuggestion(msg.suggestion!, false)}
                            className="inline-flex items-center gap-1.5 rounded-lg border border-red-300 bg-white px-3 py-1.5 text-xs font-semibold text-red-800 hover:bg-red-50"
                          >
                            <Wand2 size={13} />
                            Điền input vào form
                          </button>
                          <button
                            type="button"
                            onClick={() => onApplySuggestion(msg.suggestion!, true)}
                            className="inline-flex items-center gap-1.5 rounded-lg bg-emerald-600 px-3 py-1.5 text-xs font-semibold text-white hover:bg-emerald-500"
                          >
                            <Play size={13} />
                            Chạy test ngay
                          </button>
                        </div>
                      </div>
                    )}
                  </div>
                </div>
              );
            })}
            {isSending && (
              <div className="flex items-center gap-2 text-xs text-slate-500">
                <Loader2 size={14} className="animate-spin text-red-500" />
                <span>Đang xử lý...</span>
              </div>
            )}
            <div ref={messagesEndRef} />
          </div>
        )}

        <form
          onSubmit={(e) => {
            e.preventDefault();
            void sendPrompt(input);
          }}
          className="mt-4 flex flex-col gap-2 sm:flex-row"
        >
          <input
            type="text"
            value={input}
            onChange={(e) => setInput(e.target.value)}
            placeholder={
              activeMode === "call"
                ? "Ví dụ: Làm sao lấy HazardAlert mới nhất hoặc điểm sơ tán EmergencyShelter chuẩn NGSI-LD?"
                : "Ví dụ: Tạo test case kiểm tra 404 RFC 7807 hoặc phân tích kết quả test vừa chạy..."
            }
            disabled={isSending}
            className="min-w-0 flex-1 rounded-xl border border-slate-300 bg-white px-4 py-2.5 text-sm text-slate-900 placeholder-slate-400 focus:border-red-500 focus:ring-2 focus:ring-red-500/20 focus:outline-none"
          />
          <button
            type="submit"
            disabled={!input.trim() || isSending}
            className="inline-flex shrink-0 items-center justify-center gap-2 rounded-xl bg-red-600 px-5 py-2.5 text-sm font-semibold text-white transition hover:bg-red-500 disabled:cursor-not-allowed disabled:opacity-50"
          >
            {isSending ? <Loader2 size={15} className="animate-spin" /> : <Send size={15} />}
            Gửi
          </button>
        </form>
      </div>
    </section>
  );
}

function lastRunPreview(raw: string): string {
  return raw.slice(0, 1000);
}
