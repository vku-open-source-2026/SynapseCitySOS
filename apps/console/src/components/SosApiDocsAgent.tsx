// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 VKU.VIC
import { useCallback, useEffect, useRef, useState } from "react";
import {
  Bot,
  CheckCircle2,
  FlaskConical,
  Loader2,
  MessageSquare,
  Minimize2,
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
  content: string;
  suggestion?: SosAgentSuggestion | null;
  usedFallback?: boolean;
  model?: string;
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

function useSosAiStatus(): AiStatus {
  const [aiStatus, setAiStatus] = useState<AiStatus>("checking");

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

  return aiStatus;
}

async function askSosAiAgent(args: {
  prompt: string;
  mode: "call" | "test";
  lastTestRun?: SosTestExecutionResult | null;
  suiteResults?: SosTestExecutionResult[];
}): Promise<{
  text: string;
  suggestion: SosAgentSuggestion | null;
  usedFallback: boolean;
  model?: string;
}> {
  const { prompt, mode, lastTestRun, suiteResults } = args;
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
        bodyPreview: lastTestRun.rawBody.slice(0, 1000),
      }
    : null;

  const systemPrompt = [
    "You are the SynapseCitySOS Open Data NGSI-LD API Assistant.",
    "ALL open data on Tier-3 uses ETSI NGSI-LD v1 + ODC PDDL-1.0 exclusively.",
    `Mode: ${mode === "call" ? "Call API Helper" : "Test API Helper"}.`,
    `Base URL: ${PUBLIC_SOS_API_BASE_URL}`,
    `Endpoints: ${JSON.stringify(catalogSummary)}`,
    latestSummary ? `Latest Test Run: ${JSON.stringify(latestSummary)}` : "",
    suiteResults && suiteResults.length > 0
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
          { role: "user", content: prompt },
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
      buildSosFallbackSuggestion(prompt, mode, lastTestRun).suggestion ??
      null;
    const cleanReply = stripApiCallBlock(rawReply);

    return {
      text: cleanReply || rawReply,
      suggestion,
      usedFallback: false,
      model: data.model,
    };
  } catch {
    window.clearTimeout(timer);
    const fb = buildSosFallbackSuggestion(prompt, mode, lastTestRun);
    return {
      text: fb.text,
      suggestion: fb.suggestion ?? null,
      usedFallback: true,
    };
  }
}

function renderFormattedText(content: string) {
  const segments = content.split(/(```[\s\S]*?```)/g);
  return segments.map((segment, index) => {
    if (segment.startsWith("```")) {
      const match = segment.match(/```([\w-]*)\n?([\s\S]*?)```/);
      if (match) {
        return (
          <pre
            key={index}
            className="my-2 overflow-x-auto rounded-lg bg-slate-950 p-2.5 font-mono text-xs leading-relaxed text-slate-100 ring-1 ring-slate-800"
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

export interface SosApiCallAgentProps {
  onApplySuggestion: (suggestion: SosAgentSuggestion, autoRun: boolean) => void;
  onOpenTestPopup: () => void;
}

export function SosApiCallAgent({ onApplySuggestion, onOpenTestPopup }: SosApiCallAgentProps) {
  const aiStatus = useSosAiStatus();
  const [messages, setMessages] = useState<AgentMessage[]>([]);
  const [input, setInput] = useState("");
  const [isSending, setIsSending] = useState(false);
  const endRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    endRef.current?.scrollIntoView({ behavior: "smooth", block: "nearest" });
  }, [messages.length, isSending]);

  const sendPrompt = async (promptText: string) => {
    const trimmed = promptText.trim();
    if (!trimmed || isSending) return;
    setMessages((prev) => [...prev, { id: `u-${Date.now()}`, role: "user", content: trimmed }]);
    setInput("");
    setIsSending(true);

    const reply = await askSosAiAgent({ prompt: trimmed, mode: "call" });
    setMessages((prev) => [
      ...prev,
      {
        id: `a-${Date.now()}`,
        role: "assistant",
        content: reply.text,
        suggestion: reply.suggestion,
        usedFallback: reply.usedFallback,
        model: reply.model,
      },
    ]);
    setIsSending(false);
  };

  return (
    <section id="api-agent" className="mx-auto mb-14 max-w-6xl scroll-mt-24 px-4">
      <div className="rounded-2xl border border-red-200 bg-white p-6 shadow-sm">
        <div className="flex flex-wrap items-start justify-between gap-3">
          <div>
            <span className="inline-flex items-center gap-1.5 rounded-full bg-red-100 px-3 py-1 text-xs font-semibold text-red-700">
              <Terminal size={13} />
              Agent hỗ trợ Call API
            </span>
            <h2 className="mt-2 text-2xl font-bold text-slate-900">
              Agent hỗ trợ Call API NGSI-LD (SOS)
            </h2>
            <p className="mt-1 text-sm text-slate-600">
              Hỏi cách truy vấn HazardAlert, EmergencyEvent, EmergencyShelter theo NGSI-LD và tự điền tham số vào form Test API.
            </p>
          </div>
          <div className="flex flex-wrap items-center gap-2">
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
            <button
              type="button"
              onClick={onOpenTestPopup}
              className="inline-flex items-center gap-1.5 rounded-xl bg-emerald-600 px-3 py-1.5 text-xs font-semibold text-white transition hover:bg-emerald-500"
            >
              <FlaskConical size={13} />
              Mở chatbot Test API
            </button>
          </div>
        </div>

        <div className="mt-4 flex flex-wrap gap-2">
          {CALL_PROMPTS.map((q) => (
            <button
              key={q}
              type="button"
              disabled={isSending}
              onClick={() => void sendPrompt(q)}
              className="rounded-full border border-slate-200 bg-slate-50 px-3 py-1.5 text-left text-xs font-medium text-slate-700 transition hover:border-red-300 hover:bg-red-50 hover:text-red-800 disabled:opacity-50"
            >
              {q}
            </button>
          ))}
        </div>

        {messages.length > 0 && (
          <div className="mt-4 max-h-80 space-y-3 overflow-y-auto rounded-xl border border-slate-200 bg-slate-50 p-4">
            {messages.map((msg) => {
              const ep = msg.suggestion ? SOS_ENDPOINT_BY_KEY[msg.suggestion.endpointKey] : undefined;
              const previewReq =
                ep && msg.suggestion
                  ? buildSosEndpointRequest(ep, {
                      params: { ...getDefaultSosInput(ep).params, ...(msg.suggestion.params ?? {}) },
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
                        <span className="font-semibold">Agent hỗ trợ Call API</span>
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
            <div ref={endRef} />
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
            placeholder="Ví dụ: Làm sao lấy HazardAlert mới nhất hoặc điểm sơ tán EmergencyShelter chuẩn NGSI-LD?"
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

export interface SosApiTestChatbotPopupProps {
  isOpen: boolean;
  onOpenChange: (open: boolean) => void;
  lastTestRun: SosTestExecutionResult | null;
  onClearLastTestRun: () => void;
  onApplySuggestion: (suggestion: SosAgentSuggestion, autoRun: boolean) => void;
  pendingPrompt?: { id: number; text: string } | null;
}

export function SosApiTestChatbotPopup({
  isOpen,
  onOpenChange,
  lastTestRun,
  onClearLastTestRun,
  onApplySuggestion,
  pendingPrompt,
}: SosApiTestChatbotPopupProps) {
  const aiStatus = useSosAiStatus();
  const [messages, setMessages] = useState<AgentMessage[]>([]);
  const [input, setInput] = useState("");
  const [isSending, setIsSending] = useState(false);
  const [suiteResults, setSuiteResults] = useState<SosTestExecutionResult[]>([]);
  const [isRunningSuite, setIsRunningSuite] = useState(false);

  const handledPromptIdRef = useRef<number | null>(null);
  const messagesEndRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (isOpen) {
      messagesEndRef.current?.scrollIntoView({ behavior: "smooth", block: "nearest" });
    }
  }, [isOpen, messages.length, isSending]);

  const sendPrompt = useCallback(
    async (promptText: string) => {
      const trimmed = promptText.trim();
      if (!trimmed || isSending) return;
      setMessages((prev) => [...prev, { id: `tu-${Date.now()}`, role: "user", content: trimmed }]);
      setInput("");
      setIsSending(true);

      const reply = await askSosAiAgent({
        prompt: trimmed,
        mode: "test",
        lastTestRun,
        suiteResults,
      });

      setMessages((prev) => [
        ...prev,
        {
          id: `ta-${Date.now()}`,
          role: "assistant",
          content: reply.text,
          suggestion: reply.suggestion,
          usedFallback: reply.usedFallback,
          model: reply.model,
        },
      ]);
      setIsSending(false);
    },
    [isSending, lastTestRun, suiteResults]
  );

  useEffect(() => {
    if (!pendingPrompt) return;
    if (handledPromptIdRef.current === pendingPrompt.id) return;
    handledPromptIdRef.current = pendingPrompt.id;
    onOpenChange(true);
    void sendPrompt(pendingPrompt.text);
  }, [pendingPrompt, onOpenChange, sendPrompt]);

  const runSmokeSuite = async () => {
    if (isRunningSuite) return;
    setIsRunningSuite(true);
    setSuiteResults([]);
    const collected: SosTestExecutionResult[] = [];
    for (const tc of SOS_SMOKE_TEST_CASES) {
      const ep = SOS_ENDPOINT_BY_KEY[tc.endpointKey];
      if (!ep) continue;
      const base = getDefaultSosInput(ep);
      const res = await executeSosPublicApiTest(ep, {
        params: { ...base.params, ...(tc.params ?? {}) },
        accept: tc.accept ?? base.accept,
      });
      collected.push(res);
      setSuiteResults([...collected]);
    }
    setIsRunningSuite(false);
  };

  if (!isOpen) {
    return (
      <div className="fixed right-5 bottom-5 z-50">
        <button
          type="button"
          onClick={() => onOpenChange(true)}
          aria-label="Mở chatbot Test API"
          className="group flex items-center gap-2.5 rounded-full bg-gradient-to-r from-red-600 to-emerald-600 px-4 py-3 text-sm font-semibold text-white shadow-xl ring-4 ring-white/80 transition hover:scale-105 hover:shadow-2xl"
        >
          <span className="relative flex h-7 w-7 items-center justify-center rounded-full bg-white/20">
            <FlaskConical size={16} />
            <span
              className={`absolute -top-0.5 -right-0.5 h-2.5 w-2.5 rounded-full border-2 border-red-600 ${
                aiStatus === "ready" ? "bg-lime-300" : "bg-amber-300"
              }`}
            />
          </span>
          <span>Agent Test API</span>
          {lastTestRun && (
            <span className="rounded-full bg-white/20 px-2 py-0.5 font-mono text-[11px]">
              {lastTestRun.status || "ERR"}
            </span>
          )}
        </button>
      </div>
    );
  }

  const suitePassed = suiteResults.filter((r) => r.checks.every((c) => c.passed)).length;

  return (
    <aside
      aria-label="Agent hỗ trợ Test API"
      className="fixed right-5 bottom-5 z-50 flex h-[min(42rem,calc(100vh-5.5rem))] w-[min(27rem,calc(100vw-2rem))] flex-col overflow-hidden rounded-2xl border border-slate-200 bg-white shadow-2xl"
    >
      <div className="flex items-center justify-between gap-2 bg-gradient-to-r from-red-600 to-emerald-600 px-4 py-3 text-white">
        <div className="flex min-w-0 items-center gap-2.5">
          <div className="flex h-8 w-8 shrink-0 items-center justify-center rounded-xl bg-white/20">
            <FlaskConical size={17} />
          </div>
          <div className="min-w-0">
            <p className="truncate text-sm font-bold">Agent hỗ trợ Test API</p>
            <p className="truncate text-[11px] text-red-50/90">
              Chatbot kiểm thử SOS NGSI-LD ·{" "}
              {aiStatus === "ready" ? "AI sẵn sàng" : aiStatus === "checking" ? "Đang kiểm tra…" : "Trợ lý cục bộ"}
            </p>
          </div>
        </div>
        <button
          type="button"
          onClick={() => onOpenChange(false)}
          title="Thu gọn"
          aria-label="Thu gọn"
          className="rounded-lg p-1.5 text-white/90 transition hover:bg-white/20 hover:text-white"
        >
          <Minimize2 size={16} />
        </button>
      </div>

      <div className="flex flex-wrap items-center gap-2 border-b border-slate-200 bg-slate-50 px-3 py-2">
        <button
          type="button"
          onClick={() => void runSmokeSuite()}
          disabled={isRunningSuite}
          className="inline-flex flex-1 items-center justify-center gap-1.5 rounded-lg bg-emerald-600 px-3 py-1.5 text-xs font-semibold text-white transition hover:bg-emerald-500 disabled:opacity-50"
        >
          {isRunningSuite ? <Loader2 size={13} className="animate-spin" /> : <Play size={13} />}
          {isRunningSuite ? "Đang chạy kiểm thử..." : "Chạy bộ test NGSI-LD tự động (5 API)"}
        </button>
      </div>

      {lastTestRun && (
        <div className="flex items-center justify-between gap-2 border-b border-slate-200 bg-red-50/70 px-3 py-1.5 text-xs">
          <div className="flex min-w-0 items-center gap-1.5">
            <span className="shrink-0 font-semibold text-slate-600">Run:</span>
            <code className="truncate font-mono text-red-700">
              {lastTestRun.displayUrl.replace(PUBLIC_SOS_API_BASE_URL, "")}
            </code>
            <span
              className={`shrink-0 rounded px-1.5 py-0.5 font-mono text-[10px] font-bold ${
                lastTestRun.ok ? "bg-emerald-100 text-emerald-800" : "bg-rose-100 text-rose-800"
              }`}
            >
              {lastTestRun.status || "ERR"}
            </span>
          </div>
          <button
            type="button"
            onClick={onClearLastTestRun}
            aria-label="Bỏ gắn"
            className="shrink-0 text-slate-400 hover:text-slate-700"
          >
            <X size={13} />
          </button>
        </div>
      )}

      <div className="flex-1 space-y-3 overflow-y-auto p-3">
        {suiteResults.length > 0 && (
          <div className="rounded-xl border border-slate-200 bg-slate-50 p-2.5 text-xs">
            <div className="flex items-center justify-between gap-2">
              <span className="font-semibold text-slate-800">
                {suitePassed}/{suiteResults.length} Đạt
              </span>
              {!isRunningSuite && (
                <button
                  type="button"
                  onClick={() =>
                    void sendPrompt(
                      `Hãy phân tích kết quả bộ test NGSI-LD SOS vừa chạy (${suitePassed}/${suiteResults.length} đạt).`
                    )
                  }
                  disabled={isSending}
                  className="inline-flex items-center gap-1 rounded-md bg-slate-900 px-2 py-1 text-[11px] font-medium text-white hover:bg-slate-800"
                >
                  <Sparkles size={11} />
                  Nhờ AI phân tích
                </button>
              )}
            </div>
            <div className="mt-2 space-y-1.5">
              {suiteResults.map((res) => {
                const ok = res.checks.every((c) => c.passed);
                return (
                  <div
                    key={res.endpointKey + res.timestamp}
                    className="flex items-center justify-between gap-2 rounded-lg border border-slate-200 bg-white px-2.5 py-1.5"
                  >
                    <div className="flex min-w-0 items-center gap-1.5">
                      {ok ? (
                        <CheckCircle2 size={13} className="shrink-0 text-emerald-500" />
                      ) : (
                        <XCircle size={13} className="shrink-0 text-rose-500" />
                      )}
                      <span className="truncate font-mono text-[11px] text-slate-800">
                        {res.displayUrl.replace(PUBLIC_SOS_API_BASE_URL, "")}
                      </span>
                    </div>
                    <div className="flex shrink-0 items-center gap-1">
                      <span className="font-mono text-[10px] text-slate-500">{res.status}</span>
                      <button
                        type="button"
                        onClick={() => onApplySuggestion({ endpointKey: res.endpointKey }, true)}
                        className="rounded border border-slate-200 px-1.5 py-0.5 text-[10px] font-medium text-slate-600 hover:bg-slate-50"
                      >
                        Mở
                      </button>
                    </div>
                  </div>
                );
              })}
            </div>
          </div>
        )}

        <div className="flex flex-wrap gap-1.5">
          {TEST_PROMPTS.map((q) => (
            <button
              key={q}
              type="button"
              disabled={isSending}
              onClick={() => void sendPrompt(q)}
              className="rounded-full border border-slate-200 bg-slate-50 px-2.5 py-1 text-left text-[11px] font-medium text-slate-700 transition hover:border-emerald-300 hover:bg-emerald-50 hover:text-emerald-800 disabled:opacity-50"
            >
              {q}
            </button>
          ))}
        </div>

        {messages.length === 0 ? (
          <div className="rounded-xl border border-dashed border-slate-200 p-4 text-center text-xs text-slate-500">
            <MessageSquare size={20} className="mx-auto mb-1.5 text-emerald-500" />
            Ví dụ: Tạo test case 404 RFC 7807 hoặc phân tích kết quả test vừa chạy...
          </div>
        ) : (
          messages.map((msg) => {
            const ep = msg.suggestion ? SOS_ENDPOINT_BY_KEY[msg.suggestion.endpointKey] : undefined;
            const previewReq =
              ep && msg.suggestion
                ? buildSosEndpointRequest(ep, {
                    params: { ...getDefaultSosInput(ep).params, ...(msg.suggestion.params ?? {}) },
                    accept: msg.suggestion.accept ?? getDefaultSosInput(ep).accept,
                  })
                : null;
            return (
              <div
                key={msg.id}
                className={`flex flex-col ${msg.role === "user" ? "items-end" : "items-start"}`}
              >
                <div
                  className={`max-w-[92%] rounded-2xl px-3.5 py-2.5 text-xs ${
                    msg.role === "user"
                      ? "bg-emerald-600 text-white"
                      : "border border-slate-200 bg-slate-50 text-slate-800"
                  }`}
                >
                  {renderFormattedText(msg.content)}
                  {msg.usedFallback && (
                    <p className="mt-1.5 text-[11px] text-amber-600">
                      Đang dùng gợi ý cục bộ (AI tạm bận/giới hạn tần suất).
                    </p>
                  )}
                  {msg.suggestion && ep && previewReq && (
                    <div className="mt-2.5 rounded-xl border border-emerald-200 bg-white p-2.5">
                      <code className="block truncate font-mono text-[11px] text-slate-700">
                        {previewReq.displayUrl.replace(PUBLIC_SOS_API_BASE_URL, "")}
                      </code>
                      <div className="mt-2 flex flex-wrap gap-1.5">
                        <button
                          type="button"
                          onClick={() => onApplySuggestion(msg.suggestion!, false)}
                          className="inline-flex items-center gap-1 rounded-md border border-slate-300 bg-white px-2 py-1 text-[11px] font-semibold text-slate-700 hover:bg-slate-50"
                        >
                          <Wand2 size={11} />
                          Điền input vào form
                        </button>
                        <button
                          type="button"
                          onClick={() => onApplySuggestion(msg.suggestion!, true)}
                          className="inline-flex items-center gap-1 rounded-md bg-emerald-600 px-2 py-1 text-[11px] font-semibold text-white hover:bg-emerald-500"
                        >
                          <Play size={11} />
                          Chạy test ngay
                        </button>
                      </div>
                    </div>
                  )}
                </div>
              </div>
            );
          })
        )}

        {isSending && (
          <div className="flex items-center gap-2 text-xs text-slate-500">
            <Loader2 size={14} className="animate-spin text-emerald-500" />
            <span>Đang xử lý...</span>
          </div>
        )}
        <div ref={messagesEndRef} />
      </div>

      <form
        onSubmit={(e) => {
          e.preventDefault();
          void sendPrompt(input);
        }}
        className="flex items-center gap-2 border-t border-slate-200 bg-white p-3"
      >
        <input
          type="text"
          value={input}
          onChange={(e) => setInput(e.target.value)}
          placeholder="Hỏi hoặc yêu cầu Test API..."
          disabled={isSending}
          className="min-w-0 flex-1 rounded-xl border border-slate-300 bg-slate-50 px-3 py-2 text-xs text-slate-900 placeholder-slate-400 focus:border-emerald-500 focus:bg-white focus:ring-2 focus:ring-emerald-500/20 focus:outline-none"
        />
        <button
          type="submit"
          disabled={!input.trim() || isSending}
          aria-label="Gửi"
          className="inline-flex shrink-0 items-center justify-center rounded-xl bg-emerald-600 p-2.5 text-white transition hover:bg-emerald-500 disabled:cursor-not-allowed disabled:opacity-50"
        >
          {isSending ? <Loader2 size={14} className="animate-spin" /> : <Send size={14} />}
        </button>
      </form>
    </aside>
  );
}
