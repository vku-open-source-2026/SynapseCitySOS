// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 VKU.VIC
import { useProductCopy } from "../lib/product-copy";
import { useCallback, useEffect, useRef, useState } from "react";
import {
  ArrowUp,
  CheckCircle2,
  CornerDownRight,
  Loader2,
  Play,
  Terminal,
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
type AssistantMode = "test" | "call";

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
  "Kiểm tra capAlert theo schema CAP 1.2",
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
  mode: AssistantMode;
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
    "The Tier-3 open data API shares JSON/JSON-LD via ETSI NGSI-LD v1. HazardAlert carries the CAP 1.2 JSON profile in capAlert.json (normalized) or capAlert (keyValues). A derived Draft is not an authorized CAP alert. ODC PDDL 1.0 covers SynapseCitySOS's rights in its published open datasets. Third-party material such as NCHMF and VNDMS bulletins is subject to the source's terms.",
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
            className="my-2 overflow-x-auto rounded-md bg-slate-950 p-2 font-mono text-[11px] leading-relaxed text-slate-100 ring-1 ring-slate-800"
          >
            <code>{match[2].trim()}</code>
          </pre>
        );
      }
    }
    return (
      <div key={index} className="whitespace-pre-wrap text-xs leading-relaxed">
        {segment}
      </div>
    );
  });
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
  const uiCopy = useProductCopy();
  const aiStatus = useSosAiStatus();
  const [mode, setMode] = useState<AssistantMode>("test");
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
    async (promptText: string, overrideMode?: AssistantMode) => {
      const trimmed = promptText.trim();
      if (!trimmed || isSending) return;
      const activeMode = overrideMode ?? mode;
      setMessages((prev) => [...prev, { id: `tu-${Date.now()}`, role: "user", content: trimmed }]);
      setInput("");
      setIsSending(true);

      const reply = await askSosAiAgent({
        prompt: trimmed,
        mode: activeMode,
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
    [isSending, lastTestRun, mode, suiteResults]
  );

  useEffect(() => {
    if (!pendingPrompt) return;
    if (handledPromptIdRef.current === pendingPrompt.id) return;
    handledPromptIdRef.current = pendingPrompt.id;
    setMode("test");
    onOpenChange(true);
    void sendPrompt(pendingPrompt.text, "test");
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
          title={uiCopy("Mở trợ lý API SOS")}
          aria-label={uiCopy("Mở trợ lý API SOS")}
          className="relative flex h-12 w-12 items-center justify-center rounded-full border border-slate-700 bg-slate-900 text-white shadow-lg transition hover:bg-slate-800 focus:ring-2 focus:ring-slate-400 focus:ring-offset-2 focus:outline-none"
        >
          <Terminal size={19} />
          {lastTestRun && (
            <span
              className={`absolute top-0.5 right-0.5 h-2.5 w-2.5 rounded-full border-2 border-white ${
                lastTestRun.ok ? "bg-emerald-500" : "bg-rose-500"
              }`}
            />
          )}
        </button>
      </div>
    );
  }

  const suitePassed = suiteResults.filter((r) => r.checks.every((c) => c.passed)).length;
  const quickPrompts = mode === "call" ? CALL_PROMPTS : TEST_PROMPTS;
  const activePlaceholder =
    mode === "call"
      ? "Ví dụ: Lấy HazardAlert hoặc EmergencyShelter..."
      : "Ví dụ: Kiểm tra lỗi 404 RFC 7807 hoặc phân tích phản hồi...";
  const statusText =
    aiStatus === "ready"
      ? "Trực tuyến"
      : aiStatus === "checking"
        ? "Đang kiểm tra…"
        : aiStatus === "degraded"
          ? "Chậm"
          : "Cục bộ";

  return (
    <aside
      aria-label={uiCopy("Trợ lý API SOS NGSI-LD")}
      className="fixed right-5 bottom-5 z-50 flex h-[min(38rem,calc(100vh-5rem))] w-[min(25rem,calc(100vw-2rem))] flex-col overflow-hidden rounded-xl border border-slate-200 bg-white shadow-xl"
    >
      <div className="flex items-center justify-between gap-2 border-b border-slate-200 bg-white px-3.5 py-2.5">
        <div className="flex min-w-0 items-center gap-2">
          <Terminal size={15} className="shrink-0 text-slate-600" />
          <span className="truncate text-sm font-semibold text-slate-900">{uiCopy("Trợ lý API SOS NGSI-LD")}</span>
          <span className="inline-flex shrink-0 items-center gap-1 text-[11px] text-slate-500">
            <span
              className={`h-1.5 w-1.5 rounded-full ${
                aiStatus === "ready"
                  ? "bg-emerald-500"
                  : aiStatus === "degraded"
                    ? "bg-amber-500"
                    : "bg-slate-400"
              }`}
            />
            {statusText}
          </span>
        </div>
        <button
          type="button"
          onClick={() => onOpenChange(false)}
          title={uiCopy("Đóng")}
          aria-label={uiCopy("Đóng")}
          className="rounded-md p-1 text-slate-500 transition hover:bg-slate-100 hover:text-slate-900"
        >
          <X size={16} />
        </button>
      </div>

      <div className="flex items-center justify-between gap-2 border-b border-slate-200 bg-slate-50/80 px-3 py-2">
        <div className="inline-flex rounded-lg bg-slate-200/70 p-0.5">
          <button
            type="button"
            onClick={() => setMode("test")}
            className={`rounded-md px-2.5 py-1 text-[11px] font-medium transition ${
              mode === "test"
                ? "bg-white text-slate-900 shadow-xs"
                : "text-slate-600 hover:text-slate-900"
            }`}
          >
            {uiCopy("Test API")}
          </button>
          <button
            type="button"
            onClick={() => setMode("call")}
            className={`rounded-md px-2.5 py-1 text-[11px] font-medium transition ${
              mode === "call"
                ? "bg-white text-slate-900 shadow-xs"
                : "text-slate-600 hover:text-slate-900"
            }`}
          >
            {uiCopy("Call API")}
          </button>
        </div>

        {mode === "test" && (
          <button
            type="button"
            onClick={() => void runSmokeSuite()}
            disabled={isRunningSuite}
            className="inline-flex items-center gap-1.5 rounded-md border border-slate-300 bg-white px-2.5 py-1 text-[11px] font-medium text-slate-700 transition hover:bg-slate-100 disabled:opacity-50"
          >
            {isRunningSuite ? <Loader2 size={12} className="animate-spin" /> : <Play size={11} />}
            {isRunningSuite ? uiCopy("Đang chạy...") : uiCopy("Smoke Test (5 API)")}
          </button>
        )}
      </div>

      {lastTestRun && (
        <div className="flex items-center justify-between gap-2 border-b border-slate-200 bg-slate-50 px-3 py-1.5 text-[11px]">
          <div className="flex min-w-0 items-center gap-1.5">
            <span className="shrink-0 font-medium text-slate-500">{uiCopy("Run:")}</span>
            <code className="truncate font-mono text-slate-800">
              {lastTestRun.displayUrl.replace(PUBLIC_SOS_API_BASE_URL, "")}
            </code>
            <span
              className={`shrink-0 rounded px-1.5 py-0.5 font-mono text-[10px] font-semibold ${
                lastTestRun.ok ? "bg-emerald-100 text-emerald-800" : "bg-rose-100 text-rose-800"
              }`}
            >
              {lastTestRun.status || "ERR"}
            </span>
          </div>
          <button
            type="button"
            onClick={onClearLastTestRun}
            aria-label={uiCopy("Bỏ gắn")}
            className="shrink-0 text-slate-400 hover:text-slate-700"
          >
            <X size={13} />
          </button>
        </div>
      )}

      <div className="flex-1 space-y-2.5 overflow-y-auto p-3">
        {mode === "test" && suiteResults.length > 0 && (
          <div className="rounded-lg border border-slate-200 bg-slate-50 p-2.5 text-xs">
            <div className="flex items-center justify-between gap-2">
              <span className="font-semibold text-slate-800">
                {suitePassed}/{suiteResults.length} {" "}{uiCopy("Đạt")}
              </span>
              {!isRunningSuite && (
                <button
                  type="button"
                  onClick={() =>
                    void sendPrompt(
                      `Hãy phân tích kết quả bộ test NGSI-LD SOS vừa chạy (${suitePassed}/${suiteResults.length} đạt).`,
                      "test"
                    )
                  }
                  disabled={isSending}
                  className="rounded-md bg-slate-900 px-2 py-1 text-[11px] font-medium text-white hover:bg-slate-800 disabled:opacity-50"
                >
                  {uiCopy("Phân tích kết quả")}
                </button>
              )}
            </div>
            <div className="mt-2 space-y-1">
              {suiteResults.map((res) => {
                const ok = res.checks.every((c) => c.passed);
                return (
                  <div
                    key={res.endpointKey + res.timestamp}
                    className="flex items-center justify-between gap-2 rounded-md border border-slate-200 bg-white px-2 py-1"
                  >
                    <div className="flex min-w-0 items-center gap-1.5">
                      {ok ? (
                        <CheckCircle2 size={12} className="shrink-0 text-emerald-600" />
                      ) : (
                        <XCircle size={12} className="shrink-0 text-rose-600" />
                      )}
                      <span className="truncate font-mono text-[11px] text-slate-800">
                        {res.displayUrl.replace(PUBLIC_SOS_API_BASE_URL, "")}
                      </span>
                    </div>
                    <div className="flex shrink-0 items-center gap-1.5">
                      <span className="font-mono text-[10px] text-slate-500">{res.status}</span>
                      <button
                        type="button"
                        onClick={() => onApplySuggestion({ endpointKey: res.endpointKey }, true)}
                        className="rounded border border-slate-200 px-1.5 py-0.5 text-[10px] font-medium text-slate-600 hover:bg-slate-100"
                      >
                        {uiCopy("Mở")}
                      </button>
                    </div>
                  </div>
                );
              })}
            </div>
          </div>
        )}

        {messages.length === 0 ? (
          <div className="space-y-1.5">
            {quickPrompts.map((q) => (
              <button
                key={q}
                type="button"
                disabled={isSending}
                onClick={() => void sendPrompt(q)}
                className="w-full rounded-lg border border-slate-200 bg-white px-3 py-2 text-left text-xs text-slate-700 transition hover:border-slate-400 hover:text-slate-950 disabled:opacity-50"
              >
                {q}
              </button>
            ))}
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
                  className={`max-w-[92%] rounded-lg px-3 py-2 text-xs ${
                    msg.role === "user"
                      ? "bg-slate-900 text-white"
                      : "border border-slate-200 bg-slate-50 text-slate-800"
                  }`}
                >
                  {renderFormattedText(msg.content)}
                  {msg.usedFallback && (
                    <p className="mt-1.5 text-[11px] text-amber-600">
                      {uiCopy("Đang dùng gợi ý cục bộ (AI tạm bận/giới hạn tần suất).")}
                    </p>
                  )}
                  {msg.suggestion && ep && previewReq && (
                    <div className="mt-2 rounded-md border border-slate-200 bg-white p-2">
                      <code className="block truncate font-mono text-[11px] text-slate-700">
                        {previewReq.displayUrl.replace(PUBLIC_SOS_API_BASE_URL, "")}
                      </code>
                      <div className="mt-2 flex flex-wrap gap-1.5">
                        <button
                          type="button"
                          onClick={() => onApplySuggestion(msg.suggestion!, false)}
                          className="inline-flex items-center gap-1 rounded border border-slate-300 bg-white px-2 py-1 text-[11px] font-medium text-slate-700 hover:bg-slate-100"
                        >
                          <CornerDownRight size={11} />
                          {uiCopy("Điền vào form")}
                        </button>
                        <button
                          type="button"
                          onClick={() => onApplySuggestion(msg.suggestion!, true)}
                          className="inline-flex items-center gap-1 rounded bg-slate-900 px-2 py-1 text-[11px] font-medium text-white hover:bg-slate-800"
                        >
                          <Play size={11} />
                          {uiCopy("Chạy ngay")}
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
            <Loader2 size={13} className="animate-spin" />
            <span>{uiCopy("Đang xử lý...")}</span>
          </div>
        )}
        <div ref={messagesEndRef} />
      </div>

      <form
        onSubmit={(e) => {
          e.preventDefault();
          void sendPrompt(input);
        }}
        className="flex items-center gap-2 border-t border-slate-200 bg-white p-2.5"
      >
        <input
          type="text"
          value={input}
          onChange={(e) => setInput(e.target.value)}
          placeholder={activePlaceholder}
          disabled={isSending}
          className="min-w-0 flex-1 rounded-lg border border-slate-300 bg-white px-3 py-1.5 text-xs text-slate-900 placeholder-slate-400 focus:border-slate-500 focus:outline-none"
        />
        <button
          type="submit"
          disabled={!input.trim() || isSending}
          aria-label={uiCopy("Gửi")}
          className="inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-lg bg-slate-900 text-white transition hover:bg-slate-800 disabled:cursor-not-allowed disabled:opacity-40"
        >
          {isSending ? <Loader2 size={14} className="animate-spin" /> : <ArrowUp size={14} />}
        </button>
      </form>
    </aside>
  );
}
