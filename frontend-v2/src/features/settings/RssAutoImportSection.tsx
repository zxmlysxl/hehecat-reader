import { useCallback, useEffect, useRef, useState } from "react";
import { RefreshCw } from "lucide-react";
import { rssAutoImportApi } from "@/api/endpoints";
import type { RssAutoImportConfig } from "@/api/types";
import { cn } from "@/lib/cn";
import { notify } from "@/stores/toast";
import { Button } from "@/ui/Button";
import { Spinner, Switch } from "@/ui/Controls";
import { Input } from "@/ui/Input";

const WEEKDAYS = ["一", "二", "三", "四", "五", "六", "日"];

/** RSS 订阅源自动同步设置（与书源自动导入并排，共用同一个调度计时器） */
export function RssAutoImportSection() {
  const [cfg, setCfg] = useState<RssAutoImportConfig | null>(null);
  const [loading, setLoading] = useState(true);
  const [listUrlDraft, setListUrlDraft] = useState("");
  const [running, setRunning] = useState(false);
  const [starting, setStarting] = useState(false);
  const listUrlTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const pollTimer = useRef<ReturnType<typeof setInterval> | null>(null);

  const refresh = useCallback(async () => {
    try {
      const c = await rssAutoImportApi.status();
      setCfg(c);
      setListUrlDraft(c.listUrl);
      setRunning(c.running);
    } catch {
      /* 非管理员忽略 */
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void refresh();
  }, [refresh]);

  useEffect(() => {
    if (!running) {
      if (pollTimer.current) {
        clearInterval(pollTimer.current);
        pollTimer.current = null;
      }
      return;
    }
    pollTimer.current = setInterval(() => void refresh(), 5000);
    return () => {
      if (pollTimer.current) {
        clearInterval(pollTimer.current);
        pollTimer.current = null;
      }
    };
  }, [running, refresh]);

  const save = async (fields: Partial<RssAutoImportConfig>) => {
    setCfg((c) => (c ? { ...c, ...fields } : c));
    try {
      const next = await rssAutoImportApi.saveConfig(fields);
      setCfg(next);
      setListUrlDraft(next.listUrl);
    } catch (e) {
      notify.error(e instanceof Error ? e.message : "保存失败");
      void refresh();
    }
  };

  const onListUrlChange = (v: string) => {
    setListUrlDraft(v);
    if (listUrlTimer.current) clearTimeout(listUrlTimer.current);
    listUrlTimer.current = setTimeout(() => void save({ listUrl: v }), 600);
  };

  const runSync = async () => {
    setStarting(true);
    try {
      const res = await rssAutoImportApi.run();
      notify.success(res.message || "已在后台开始同步");
      setRunning(true);
      void refresh();
    } catch (e) {
      notify.error(e instanceof Error ? e.message : "启动失败");
    } finally {
      setStarting(false);
    }
  };

  const lastRunLabel = cfg?.lastRunAt
    ? new Date(cfg.lastRunAt).toLocaleString("zh-CN")
    : "从未";

  return (
    <section className="space-y-4 border-t border-line/60 pt-5">
      <div className="flex items-center justify-between gap-3">
        <div>
          <h3 className="text-sm font-semibold">RSS 订阅源自动同步</h3>
          <p className="text-xs text-muted">
            定时从合集站增量拉取新的 RSS 订阅源（与书源自动导入共用一个调度计时器，开关各自独立）
          </p>
        </div>
        <div className="flex shrink-0 items-center gap-2">
          {cfg && (
            <Button
              size="sm"
              variant="secondary"
              disabled={running || starting}
              onClick={() => void runSync()}
            >
              <RefreshCw className={cn("size-3.5", (running || starting) && "animate-spin")} />
              立即同步
            </Button>
          )}
          {cfg && (
            <Switch checked={cfg.enabled} onChange={(v) => void save({ enabled: v })} />
          )}
        </div>
      </div>

      {loading ? (
        <div className="flex items-center justify-center py-6">
          <Spinner label="加载中…" />
        </div>
      ) : !cfg ? (
        <div className="text-xs text-muted">仅管理员可配置 RSS 自动同步</div>
      ) : (
        <div className="space-y-4">
          <div className="flex items-center gap-2">
            <span className="shrink-0 text-xs text-muted">列表页地址</span>
            <Input
              value={listUrlDraft}
              onChange={(e) => onListUrlChange(e.target.value)}
              onBlur={() => {
                if (listUrlTimer.current) {
                  clearTimeout(listUrlTimer.current);
                  listUrlTimer.current = null;
                }
                if (listUrlDraft !== cfg.listUrl) void save({ listUrl: listUrlDraft });
              }}
              placeholder="https://…/index.html"
              className="w-full"
            />
          </div>

          <div className="space-y-2">
            <div className="text-xs text-muted">执行时间</div>
            <div className="flex flex-wrap items-center gap-3">
              <div className="flex items-center gap-2">
                <label className="flex cursor-pointer items-center gap-1 text-xs">
                  <input
                    type="radio"
                    checked={cfg.scheduleType === "daily"}
                    onChange={() => void save({ scheduleType: "daily" })}
                  />
                  每天
                </label>
                <label className="flex cursor-pointer items-center gap-1 text-xs">
                  <input
                    type="radio"
                    checked={cfg.scheduleType === "weekly"}
                    onChange={() => void save({ scheduleType: "weekly" })}
                  />
                  每周
                </label>
              </div>
              <input
                type="time"
                value={cfg.dailyTime}
                onChange={(e) => void save({ dailyTime: e.target.value })}
                className="rounded-md border border-line bg-transparent px-2 py-1 text-xs"
              />
              {cfg.scheduleType === "weekly" && (
                <div className="flex gap-1">
                  {WEEKDAYS.map((d, i) => (
                    <button
                      key={i}
                      type="button"
                      className={cn(
                        "h-7 w-7 rounded text-xs transition-colors",
                        cfg.weeklyDays.includes(i) ? "bg-accent text-white" : "bg-subtle",
                      )}
                      onClick={() => {
                        const days = cfg.weeklyDays.includes(i)
                          ? cfg.weeklyDays.filter((x) => x !== i)
                          : [...cfg.weeklyDays, i];
                        void save({ weeklyDays: days });
                      }}
                    >
                      {d}
                    </button>
                  ))}
                </div>
              )}
            </div>
          </div>

          <div className="space-y-1 text-xs text-muted">
            <div>上次执行：{lastRunLabel}</div>
            {cfg.lastResult && <div>结果：{cfg.lastResult}</div>}
            <div>上次导入：{cfg.lastImportedCount} 个订阅源</div>
            <div>增量游标：{cfg.lastId}</div>
          </div>

          {running && (
            <div className="flex items-center gap-2 rounded-lg bg-accent-soft/60 px-3 py-2 text-xs">
              <Spinner />
              <span className="text-accent">{cfg.taskProgress || "正在后台同步…"}</span>
            </div>
          )}
          {!running && cfg.taskState === "done" && cfg.taskProgress && (
            <div className="text-xs text-success">✓ {cfg.taskProgress}</div>
          )}
          {!running && cfg.taskState === "error" && cfg.taskProgress && (
            <div className="text-xs text-danger">✗ {cfg.taskProgress}</div>
          )}
        </div>
      )}
    </section>
  );
}
