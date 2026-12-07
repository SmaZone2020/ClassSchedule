import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Button } from "@/components/motion/button";
import { Choice } from "./Choice";
import { ToggleRow } from "./Field";

export interface XiqueerAccount {
  schoolCode: string;
  schoolName: string;
  account: string;
  userName: string;
  termCode: string;
  termName: string;
  autoRefreshDays: number;
  lastRefresh: string | null;
}

const REFRESH_OPTIONS = [
  { value: "1", label: "每 1 天" },
  { value: "3", label: "每 3 天" },
  { value: "7", label: "每 7 天" },
  { value: "14", label: "每 14 天" }
];

function formatTime(value: string | null): string {
  if (!value) return "从未刷新";
  const date = value.slice(0, 10);
  const time = value.slice(11, 16);
  return time ? `${date} ${time}` : date;
}

interface XiqueerAccountCardProps {
  account: XiqueerAccount;
  onChanged: (account: XiqueerAccount) => void;
  onLoggedOut: () => void;
  onRefreshed: () => void;
}

export function XiqueerAccountCard({
  account,
  onChanged,
  onLoggedOut,
  onRefreshed
}: XiqueerAccountCardProps) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [message, setMessage] = useState<string | null>(null);

  const changeRefresh = async (value: string) => {
    setError(null);
    setBusy(true);
    try {
      const next = await invoke<XiqueerAccount>("xiqueer_set_auto_refresh", {
        days: Number(value)
      });
      onChanged(next);
    } catch (err) {
      setError(String(err));
    } finally {
      setBusy(false);
    }
  };

  const refreshNow = async () => {
    setError(null);
    setMessage("正在刷新课表…");
    setBusy(true);
    try {
      const text = await invoke<string>("xiqueer_refresh_now");
      setMessage(text);
      onRefreshed();
    } catch (err) {
      setMessage(null);
      setError(String(err));
    } finally {
      setBusy(false);
    }
  };

  const logout = async () => {
    setError(null);
    setBusy(true);
    try {
      await invoke("xiqueer_logout");
      onLoggedOut();
    } catch (err) {
      setError(String(err));
    } finally {
      setBusy(false);
    }
  };

  const identity = account.userName || account.account;

  return (
    <div className="flex flex-col gap-3 rounded-2xl border border-border bg-card/60 p-4">
      <div className="flex items-start justify-between gap-3">
        <div className="min-w-0">
          <div className="truncate text-sm font-semibold text-foreground">{identity}</div>
          <div className="mt-0.5 truncate text-xs text-muted-foreground">
            {account.schoolName || account.schoolCode}
            {account.termName ? ` · ${account.termName}` : ""}
          </div>
        </div>
        <Button
          variant="outline"
          size="sm"
          className="border-destructive text-destructive hover:bg-destructive/10 hover:text-destructive"
          onClick={logout}
          disabled={busy}
        >
          登出
        </Button>
      </div>

      <ToggleRow label="自动刷新" hint={`上次刷新：${formatTime(account.lastRefresh)}`}>
        <div className="w-32">
          <Choice
            value={String(account.autoRefreshDays)}
            onChange={changeRefresh}
            options={REFRESH_OPTIONS}
          />
        </div>
      </ToggleRow>

      <div>
        <Button variant="secondary" size="sm" onClick={refreshNow} disabled={busy}>
          立即刷新
        </Button>
      </div>

      {error ? <p className="text-sm text-destructive">{error}</p> : null}
      {message ? (
        <p className="text-xs leading-relaxed text-muted-foreground">{message}</p>
      ) : null}
    </div>
  );
}
