import { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { PeriodTime, Settings } from "../types";
import {
  Card,
  CardContent,
  CardHeader,
  CardTitle
} from "@/components/motion/card";
import { Button } from "@/components/motion/button";
import { Input } from "@/components/motion/input";
import { Choice } from "./Choice";
import { XiqueerAccountCard, type XiqueerAccount } from "./XiqueerAccountCard";
interface SchoolInfo {
  name: string;
  code: string;
}

interface TermInfo {
  code: string;
  name: string;
  current: boolean;
}

interface LoginResult {
  schoolName: string;
  userName: string;
  terms: TermInfo[];
}

interface ImportResult {
  weeks: number;
  sessions: number;
  periods: { index: number; start: string; end: string }[];
  warnings: string[];
}

interface XiqueerSectionProps {
  onChange: (patch: Partial<Settings>) => void;
  onImported: () => void;
}

export function XiqueerSection({ onChange, onImported }: XiqueerSectionProps) {
  const [account, setAccount] = useState<XiqueerAccount | null>(null);
  const [school, setSchool] = useState("");
  const [loginAccount, setLoginAccount] = useState("");
  const [password, setPassword] = useState("");

  const [suggestions, setSuggestions] = useState<SchoolInfo[]>([]);
  const [selectedSchool, setSelectedSchool] = useState<SchoolInfo | null>(null);
  const [searching, setSearching] = useState(false);

  const [session, setSession] = useState<LoginResult | null>(null);
  const [term, setTerm] = useState("");
  const [busy, setBusy] = useState(false);
  const [termLoading, setTermLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [message, setMessage] = useState<string | null>(null);
  const [version, setVersion] = useState<string | null>(null);

  const searchTimer = useRef<number | null>(null);

  const restoreSession = useCallback(async () => {
    setTermLoading(true);
    try {
      const result = await invoke<LoginResult>("xiqueer_restore_session");
      setSession(result);
      setTerm((previous) => previous || (result.terms.find((item) => item.current)?.code ?? ""));
    } catch (err) {
      setError(String(err));
    } finally {
      setTermLoading(false);
    }
  }, []);

  const loadAccount = useCallback(() => {
    invoke<XiqueerAccount | null>("xiqueer_get_account")
      .then((value) => {
        setAccount(value);
        setLoginAccount((previous) => previous || value?.account || "");
        if (value?.schoolCode) {
          setSchool((previous) => previous || value.schoolName || "");
          setSelectedSchool((previous) =>
            previous ?? { name: value.schoolName, code: value.schoolCode }
          );
          restoreSession();
        }
      })
      .catch(() => setAccount(null));
  }, [restoreSession]);

  useEffect(() => {
    invoke<string>("xiqueer_app_version")
      .then(setVersion)
      .catch(() => setVersion(null));
  }, []);

  useEffect(() => {
    loadAccount();
  }, [loadAccount]);

  useEffect(() => {
    if (!account) return;
    setSchool((previous) => previous || account.schoolName || "");
    setSelectedSchool((previous) =>
      previous ?? { name: account.schoolName, code: account.schoolCode }
    );
    restoreSession();
  }, [account, restoreSession]);

  const search = useCallback(async (keyword: string) => {
    if (keyword.trim().length < 2) {
      setSuggestions([]);
      return;
    }
    setSearching(true);
    try {
      const list = await invoke<SchoolInfo[]>("xiqueer_search_schools", { keyword });
      setSuggestions(list);
    } catch {
      setSuggestions([]);
    } finally {
      setSearching(false);
    }
  }, []);

  const onSchoolChange = (value: string) => {
    setSchool(value);
    setSelectedSchool(null);
    setSession(null);
    setTerm("");
    setError(null);
    if (searchTimer.current) window.clearTimeout(searchTimer.current);
    searchTimer.current = window.setTimeout(() => search(value), 400);
  };

  const login = async () => {
    if (!selectedSchool) {
      setError("请先搜索并选择学校");
      return;
    }
    if (!loginAccount.trim()) {
      setError("请填写账号");
      return;
    }
    if (!password) {
      setError("请填写密码");
      return;
    }

    setBusy(true);
    setError(null);
    setMessage(null);
    try {
      const result = await invoke<LoginResult>("xiqueer_login", {
        schoolCode: selectedSchool.code,
        schoolName: selectedSchool.name,
        account: loginAccount,
        password
      });
      setSession(result);
      const current = result.terms.find((item) => item.current) ?? result.terms[0];
      setTerm(current?.code ?? "");
      setMessage(
        result.terms.length
          ? `登录成功，共 ${result.terms.length} 个学期`
          : "登录成功，但没有可选学期"
      );

      const saved = await invoke<XiqueerAccount>("xiqueer_save_account", {
        account: {
          schoolCode: selectedSchool.code,
          schoolName: result.schoolName || selectedSchool.name,
          account: loginAccount.trim(),
          password,
          userName: result.userName,
          termCode: current?.code ?? "",
          termName: current?.name ?? ""
        }
      });
      setAccount(saved);
      setPassword("");
    } catch (err) {
      setSession(null);
      setError(String(err));
    } finally {
      setBusy(false);
    }
  };

  const ensureSession = async (): Promise<LoginResult | null> => {
    if (session) return session;
    setTermLoading(true);
    try {
      const result = await invoke<LoginResult>("xiqueer_restore_session");
      setSession(result);
      setTerm((previous) => previous || (result.terms.find((item) => item.current)?.code ?? ""));
      return result;
    } catch (err) {
      setError(String(err));
      return null;
    } finally {
      setTermLoading(false);
    }
  };

  const importTerm = async () => {
    if (!term) return;
    const currentSession = session ?? (await ensureSession());
    if (!currentSession) return;
    const target = currentSession.terms.find((item) => item.code === term);
    setBusy(true);
    setError(null);
    setMessage("正在拉取课表，可能需要几十秒…");
    try {
      const result = await invoke<ImportResult>("xiqueer_import", {
        termCode: term,
        termName: target?.name ?? ""
      });

      if (result.periods.length) {
        const periods: PeriodTime[] = result.periods.map((slot) => ({
          index: slot.index,
          start: slot.start,
          end: slot.end
        }));
        onChange({ periods });
      }

      setMessage(
        `导入完成：${result.weeks} 周，${result.sessions} 节课` +
          (result.warnings.length ? `（${result.warnings.join("；")}）` : "")
      );
      onImported();
    } catch (err) {
      setMessage(null);
      setError(String(err));
    } finally {
      setBusy(false);
    }
  };

  const onAccountChanged = (next: XiqueerAccount) => {
    setAccount(next);
    setMessage("自动刷新周期已更新");
  };

  const onLoggedOut = () => {
    setAccount(null);
    setSession(null);
    setTerm("");
    setPassword("");
    setSchool("");
    setSelectedSchool(null);
    setMessage("已退出喜鹊儿账号");
  };

  const onRefreshed = () => {
    loadAccount();
    onImported();
  };

  const termOptions = (session?.terms ?? []).map((item) => ({
    value: item.code,
    label: item.current ? `${item.name}（当前学期）` : item.name || item.code
  }));

  return (
    <Card>
      <CardHeader>
        <CardTitle as="h2">从喜鹊儿导入</CardTitle>
      </CardHeader>
      <CardContent className="flex flex-col gap-4">
        {account ? (
          <XiqueerAccountCard
            account={account}
            onChanged={onAccountChanged}
            onLoggedOut={onLoggedOut}
            onRefreshed={onRefreshed}
          />
        ) : null}

        {account ? (
          <div className="flex flex-col gap-3 sm:flex-row sm:items-end">
            <div className="min-w-0 flex-1">
              <Choice
                label="学期"
                value={term}
                onChange={setTerm}
                options={termOptions}
                placeholder={termLoading ? "正在获取学期…" : "选择学期"}
              />
            </div>
            <Button onClick={importTerm} disabled={busy || !term}>
              导入课表
            </Button>
          </div>
        ) : (
          <>
            <div className="relative flex flex-col gap-2">
              <Input
                label="学校"
                value={school}
                onChange={onSchoolChange}
                placeholder="输入学校名称，例如：郑州大学"
              />
              {selectedSchool ? (
                <p className="px-1 text-xs text-muted-foreground">
                  已选择：{selectedSchool.name}（{selectedSchool.code}）
                </p>
              ) : searching ? (
                <p className="px-1 text-xs text-muted-foreground">搜索中…</p>
              ) : suggestions.length ? (
                <div className="flex flex-wrap gap-1.5">
                  {suggestions.map((item) => (
                    <Button
                      key={item.code}
                      variant="secondary"
                      size="sm"
                      onClick={() => {
                        setSelectedSchool(item);
                        setSchool(item.name);
                        setSuggestions([]);
                        setSession(null);
                        setTerm("");
                      }}
                    >
                      {item.name}
                    </Button>
                  ))}
                </div>
              ) : null}
            </div>

            <div className="grid gap-4 sm:grid-cols-2">
              <Input
                label="账号"
                value={loginAccount}
                onChange={setLoginAccount}
                placeholder="学号 / 工号"
              />
              <Input
                label="密码"
                type="password"
                value={password}
                onChange={setPassword}
                placeholder={account ? "已保存，留空则沿用" : "登录密码"}
              />
            </div>

            <div className="flex flex-wrap items-center gap-2">
              <Button onClick={login} disabled={busy}>
                登录
              </Button>
              {version ? (
                <span className="text-xs text-muted-foreground">喜鹊儿版本 {version}</span>
              ) : null}
            </div>
          </>
        )}

        {error ? <p className="text-sm text-destructive">{error}</p> : null}
        {message ? (
          <p className="text-sm leading-relaxed text-muted-foreground">{message}</p>
        ) : null}
      </CardContent>
    </Card>
  );
}
