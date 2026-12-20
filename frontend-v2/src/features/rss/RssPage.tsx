import React from "react";
import {
  AlertCircle,
  Download,
  ExternalLink,
  Inbox,
  Plus,
  RefreshCw,
  Rss,
  Trash2,
} from "lucide-react";

import { rssApi, rssAutoImportApi } from "@/api/endpoints";
import type { RssArticle, RssAutoImportConfig, RssSource } from "@/api/types";
import { cn } from "@/lib/cn";
import { notify } from "@/stores/toast";
import { Button } from "@/ui/Button";
import { EmptyView, Spinner, Switch } from "@/ui/Controls";
import { Input } from "@/ui/Input";

/** RSS 订阅页：源列表 → 文章列表 → 正文 */
export default function RssPage() {
  const [sources, setSources] = React.useState<RssSource[]>([]);
  const [loading, setLoading] = React.useState(true);
  const [selected, setSelected] = React.useState<string>("");
  const [articles, setArticles] = React.useState<RssArticle[]>([]);
  const [articlesLoading, setArticlesLoading] = React.useState(false);
  const [active, setActive] = React.useState<RssArticle | null>(null);
  const [content, setContent] = React.useState("");
  const [contentLoading, setContentLoading] = React.useState(false);
  const [subUrl, setSubUrl] = React.useState("");
  const [importing, setImporting] = React.useState(false);
  const [cfg, setCfg] = React.useState<RssAutoImportConfig | null>(null);
  const [listUrlDraft, setListUrlDraft] = React.useState("");
  const [running, setRunning] = React.useState(false);
  const fileRef = React.useRef<HTMLInputElement | null>(null);
  const listUrlTimer = React.useRef<ReturnType<typeof setTimeout> | null>(null);

  const loadSources = React.useCallback(async () => {
    try {
      const list = await rssApi.list();
      setSources(list);
      setSelected((cur) => cur || list[0]?.sourceUrl || "");
    } catch (e) {
      notify.error(e instanceof Error ? e.message : "读取订阅源失败");
    } finally {
      setLoading(false);
    }
  }, []);

  const loadConfig = React.useCallback(async () => {
    try {
      const c = await rssAutoImportApi.status();
      setCfg(c);
      setListUrlDraft(c.listUrl);
      setRunning(c.running);
    } catch {
      /* 非管理员忽略 */
    }
  }, []);

  React.useEffect(() => {
    void loadSources();
    void loadConfig();
  }, [loadSources, loadConfig]);

  // 选中源 → 拉文章
  React.useEffect(() => {
    if (!selected) {
      setArticles([]);
      return;
    }
    let cancelled = false;
    setArticlesLoading(true);
    setActive(null);
    setContent("");
    void rssApi
      .articles(selected)
      .then((list) => {
        if (!cancelled) setArticles(list);
      })
      .catch((e) => {
        if (!cancelled) {
          notify.error(e instanceof Error ? e.message : "拉取文章失败");
          setArticles([]);
        }
      })
      .finally(() => {
        if (!cancelled) setArticlesLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [selected]);

  const openArticle = async (a: RssArticle) => {
    setActive(a);
    setContent("");
    setContentLoading(true);
    try {
      const res = await rssApi.articleContent({
        sourceUrl: a.sourceUrl,
        link: a.link,
        title: a.title,
        description: a.description,
        content: a.content,
      });
      setContent(res.content || a.description || "");
    } catch (e) {
      notify.error(e instanceof Error ? e.message : "获取正文失败");
      setContent(a.description || "");
    } finally {
      setContentLoading(false);
    }
  };

  const importRemote = async () => {
    const url = subUrl.trim();
    if (!url.startsWith("http")) {
      notify.error("订阅地址必须以 http 开头");
      return;
    }
    setImporting(true);
    try {
      const res = await rssApi.importRemote(url);
      notify.success(`导入 ${res.total} 个订阅源（新增 ${res.inserted}）`);
      setSubUrl("");
      await loadSources();
    } catch (e) {
      notify.error(e instanceof Error ? e.message : "导入失败");
    } finally {
      setImporting(false);
    }
  };

  const importFile = async (file: File) => {
    setImporting(true);
    try {
      const text = await file.text();
      const parsed = JSON.parse(text) as unknown;
      const list = Array.isArray(parsed)
        ? parsed
        : ((parsed as { sources?: unknown[] })?.sources ?? []);
      const res = await rssApi.importSources(list as RssSource[]);
      notify.success(`导入 ${res.total} 个订阅源（新增 ${res.inserted}）`);
      await loadSources();
    } catch (e) {
      notify.error(e instanceof Error ? e.message : "导入失败");
    } finally {
      setImporting(false);
    }
  };

  const removeSource = async (src: RssSource) => {
    try {
      await rssApi.remove(src.sourceUrl);
      notify.success(`已删除「${src.sourceName}」`);
      if (selected === src.sourceUrl) setSelected("");
      await loadSources();
    } catch (e) {
      notify.error(e instanceof Error ? e.message : "删除失败");
    }
  };

  const saveCfg = async (fields: Partial<RssAutoImportConfig>) => {
    setCfg((c) => (c ? { ...c, ...fields } : c));
    try {
      const next = await rssAutoImportApi.saveConfig(fields);
      setCfg(next);
      setListUrlDraft(next.listUrl);
    } catch (e) {
      notify.error(e instanceof Error ? e.message : "保存失败");
      void loadConfig();
    }
  };

  const onListUrlChange = (v: string) => {
    setListUrlDraft(v);
    if (listUrlTimer.current) clearTimeout(listUrlTimer.current);
    listUrlTimer.current = setTimeout(() => void saveCfg({ listUrl: v }), 600);
  };

  const runSync = async () => {
    try {
      const res = await rssAutoImportApi.run();
      notify.success(res.message || "已在后台开始同步");
      setRunning(true);
      void loadConfig();
    } catch (e) {
      notify.error(e instanceof Error ? e.message : "启动失败");
    }
  };

  const current = sources.find((s) => s.sourceUrl === selected) || null;

  return (
    <div className="mx-auto w-full max-w-6xl space-y-4 px-3 pb-10 pt-4 sm:px-4">
      {/* 头部 */}
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h1 className="flex items-center gap-2 text-base font-semibold">
            <Rss className="size-4 text-accent" />
            RSS 订阅
          </h1>
          <p className="text-xs text-muted">
            导入阅读3.0 订阅源 / 标准 RSS，查看订阅文章
          </p>
        </div>
        <div className="flex items-center gap-2">
          <Button variant="secondary" size="sm" onClick={() => void loadSources()}>
            <RefreshCw className="size-3.5" />
            刷新
          </Button>
          <Button variant="secondary" size="sm" onClick={() => fileRef.current?.click()}>
            <Plus className="size-3.5" />
            导入 JSON
          </Button>
          <input
            ref={fileRef}
            type="file"
            accept=".json,application/json"
            className="hidden"
            onChange={(e) => {
              const f = e.target.files?.[0];
              if (f) void importFile(f);
              e.target.value = "";
            }}
          />
        </div>
      </div>

      {/* 订阅地址 */}
      <div className="flex flex-wrap items-center gap-2">
        <Input
          value={subUrl}
          onChange={(e) => setSubUrl(e.target.value)}
          placeholder="粘贴订阅 JSON 地址，如 https://…/rsss/json/id/1.json"
          className="min-w-0 flex-1"
        />
        <Button size="sm" disabled={importing} onClick={() => void importRemote()}>
          <Download className="size-3.5" />
          订阅
        </Button>
      </div>

      {/* 自动同步 */}
      {cfg && (
        <div className="space-y-3 rounded-2xl border border-line bg-elevated/60 p-3">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div>
              <h3 className="text-sm font-semibold">订阅源自动同步</h3>
              <p className="text-xs text-muted">
                定时从合集站增量拉取新的订阅源（上次：
                {cfg.lastRunAt ? new Date(cfg.lastRunAt).toLocaleString("zh-CN") : "从未"}
                {cfg.lastResult ? ` · ${cfg.lastResult.slice(0, 60)}` : ""}）
              </p>
            </div>
            <div className="flex items-center gap-2">
              <Switch checked={cfg.enabled} onChange={(v) => void saveCfg({ enabled: v })} />
              <Button size="sm" variant="secondary" disabled={running} onClick={() => void runSync()}>
                <RefreshCw className={cn("size-3.5", running && "animate-spin")} />
                立即同步
              </Button>
            </div>
          </div>
          <div className="flex flex-wrap items-center gap-2">
            <span className="shrink-0 text-xs text-muted">列表页地址</span>
            <Input
              value={listUrlDraft}
              onChange={(e) => onListUrlChange(e.target.value)}
              className="min-w-0 flex-1"
            />
            <select
              value={cfg.scheduleType}
              onChange={(e) =>
                void saveCfg({ scheduleType: e.target.value as "daily" | "weekly" })
              }
              className="rounded-lg border border-line bg-elevated px-2 py-1.5 text-xs"
            >
              <option value="daily">每天</option>
              <option value="weekly">每周</option>
            </select>
            <Input
              value={cfg.dailyTime}
              onChange={(e) => void saveCfg({ dailyTime: e.target.value })}
              className="w-24"
            />
          </div>
          {cfg.taskState === "running" ? (
            <p className="text-xs text-muted">{cfg.taskProgress || "同步中…"}</p>
          ) : null}
        </div>
      )}

      {/* 三栏 */}
      <div className="grid gap-3 lg:grid-cols-[240px_minmax(0,320px)_minmax(0,1fr)]">
        {/* 源列表 */}
        <div className="rounded-2xl border border-line bg-elevated/60 p-2">
          <h2 className="px-1 pb-2 text-xs font-semibold text-muted">
            订阅源（{sources.length}）
          </h2>
          {loading ? (
            <div className="flex justify-center py-6">
              <Spinner label="加载中…" />
            </div>
          ) : sources.length === 0 ? (
            <EmptyView title="还没有订阅源" description="粘贴订阅地址或导入 JSON 文件" />
          ) : (
            <ul className="max-h-[60vh] space-y-1 overflow-y-auto">
              {sources.map((s) => (
                <li key={s.sourceUrl}>
                  <button
                    type="button"
                    onClick={() => setSelected(s.sourceUrl)}
                    className={cn(
                      "flex w-full items-center gap-2 rounded-xl px-2 py-2 text-left text-xs transition-colors",
                      selected === s.sourceUrl
                        ? "bg-accent-soft text-accent"
                        : "text-ink hover:bg-elevated",
                    )}
                  >
                    <Rss className="size-3.5 shrink-0" />
                    <span className="min-w-0 flex-1 truncate">{s.sourceName}</span>
                    <span
                      role="button"
                      tabIndex={0}
                      onClick={(e) => {
                        e.stopPropagation();
                        void removeSource(s);
                      }}
                      onKeyDown={(e) => {
                        if (e.key === "Enter") {
                          e.stopPropagation();
                          void removeSource(s);
                        }
                      }}
                      className="shrink-0 cursor-pointer rounded-md p-1 text-muted hover:text-danger"
                    >
                      <Trash2 className="size-3.5" />
                    </span>
                  </button>
                </li>
              ))}
            </ul>
          )}
        </div>

        {/* 文章列表 */}
        <div className="rounded-2xl border border-line bg-elevated/60 p-2">
          <h2 className="px-1 pb-2 text-xs font-semibold text-muted">
            文章{current ? ` · ${current.sourceName}` : ""}
          </h2>
          {articlesLoading ? (
            <div className="flex justify-center py-6">
              <Spinner label="拉取中…" />
            </div>
          ) : articles.length === 0 ? (
            <EmptyView title="暂无文章" description="该订阅源没有解析到内容" />
          ) : (
            <ul className="max-h-[60vh] space-y-1 overflow-y-auto">
              {articles.map((a, i) => (
                <li key={`${a.link}-${i}`}>
                  <button
                    type="button"
                    onClick={() => void openArticle(a)}
                    className={cn(
                      "w-full rounded-xl px-2 py-2 text-left transition-colors",
                      active?.link === a.link && active?.title === a.title
                        ? "bg-accent-soft"
                        : "hover:bg-elevated",
                    )}
                  >
                    <span className="block truncate text-xs font-medium text-ink">{a.title}</span>
                    <span className="block truncate text-[11px] text-muted">
                      {a.pubDate || a.description || a.link}
                    </span>
                  </button>
                </li>
              ))}
            </ul>
          )}
        </div>

        {/* 正文 */}
        <div className="rounded-2xl border border-line bg-elevated/60 p-3">
          {contentLoading ? (
            <div className="flex justify-center py-8">
              <Spinner label="加载正文…" />
            </div>
          ) : active ? (
            <article className="space-y-3">
              <h2 className="text-sm font-semibold text-ink">{active.title}</h2>
              <div className="flex flex-wrap items-center gap-2 text-[11px] text-muted">
                {active.pubDate ? <span>{active.pubDate}</span> : null}
                {active.link ? (
                  <a
                    href={active.link}
                    target="_blank"
                    rel="noreferrer"
                    className="inline-flex items-center gap-1 text-accent hover:underline"
                  >
                    <ExternalLink className="size-3" />
                    原文
                  </a>
                ) : null}
              </div>
              {content ? (
                <div
                  className="prose-reader max-w-none text-sm leading-relaxed text-ink"
                  dangerouslySetInnerHTML={{ __html: content }}
                />
              ) : (
                <p className="text-xs text-muted">（无正文）</p>
              )}
            </article>
          ) : (
            <EmptyView
              title="选择一篇文章"
              description="左侧选订阅源，中间选文章"
              icon={<Inbox className="size-5" />}
            />
          )}
          {!current && !loading ? (
            <p className="mt-3 flex items-center gap-1 text-[11px] text-muted">
              <AlertCircle className="size-3" />
              还没有订阅源
            </p>
          ) : null}
        </div>
      </div>
    </div>
  );
}
