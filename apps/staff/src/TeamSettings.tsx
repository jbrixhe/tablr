import { useCallback, useEffect, useState } from "react";
import { Button } from "@tablr/ui/components/button";
import {
  auditLog,
  changeEmails,
  changeRole,
  devices as fetchDevices,
  emails as fetchEmails,
  invite,
  members as fetchMembers,
  removeMember,
  revokeDevice,
  startPairing,
  type AuditEntry,
  type Device,
  type Emails,
  type Member,
  type Role,
} from "./api";
import type { Language, Words } from "./i18n";
import { Field, input, takeDraft, useSave, type Gate } from "./settingsKit";

type Props = { restaurant: string; gate: Gate; lang: Language; w: Words };

const locale = (lang: Language) => (lang === "fr" ? "fr-BE" : "en-GB");

/** An instant as "5 déc. 2026, 19:30" on this device. */
function when(at: string, lang: Language): string {
  return new Date(at).toLocaleString(locale(lang), {
    dateStyle: "medium",
    timeStyle: "short",
  });
}

function day(at: string, lang: Language): string {
  return new Date(at).toLocaleDateString(locale(lang), { dateStyle: "medium" });
}

/** Loads a list, and loads it again after each change. */
function useList<T>(fetch: () => Promise<T>) {
  const [data, setData] = useState<T | null>(null);
  const [failed, setFailed] = useState(false);
  const load = useCallback(
    () => fetch().then(setData, () => setFailed(true)),
    [fetch],
  );
  useEffect(() => {
    load();
  }, [load]);
  return { data, failed, load };
}

/** The Restaurant's Managers and Staff: invite, change roles, remove. */
export function TeamSettings({ restaurant, gate, lang, w }: Props) {
  const get = useCallback(() => fetchMembers(restaurant), [restaurant]);
  const { data, failed, load } = useList(get);
  const { busy, save, note } = useSave(w, gate, "team");
  const [fresh, setFresh] = useState({
    name: "",
    email: "",
    language: lang,
    role: "staff" as Role,
  });
  const [result, setResult] = useState<string | null>(null);

  if (failed) return <p role="alert">{w.error}</p>;
  if (!data) return <p className="text-muted-foreground">{w.loading}</p>;
  const locked = busy || gate.locked;
  const act = async <T,>(action: () => Promise<T>) => {
    setResult(null);
    const done = await save(null, action);
    if (done !== null) await load();
    return done;
  };
  const roleName = (r: Role) => (r === "manager" ? w.roleManager : w.roleStaff);

  return (
    <div className="space-y-8">
      <ul className="divide-y divide-border">
        {data.map((m: Member) => (
          <li
            key={m.person}
            aria-label={m.name}
            className="flex flex-wrap items-center gap-3 py-3"
          >
            <div className="min-w-0 flex-1">
              <p className="font-medium">{m.name}</p>
              <p className="text-sm text-muted-foreground">
                {[m.email, !m.joined_at && w.notJoined]
                  .filter(Boolean)
                  .join(" · ")}
              </p>
            </div>
            <select
              aria-label={`${w.role}: ${m.name}`}
              className={input}
              value={m.role}
              disabled={locked}
              onChange={(e) =>
                act(() =>
                  changeRole(restaurant, m.person, e.target.value as Role),
                )
              }
            >
              {(["manager", "staff"] as const).map((r) => (
                <option key={r} value={r}>
                  {roleName(r)}
                </option>
              ))}
            </select>
            <Button
              variant="ghost"
              className="text-destructive"
              disabled={locked}
              onClick={() => act(() => removeMember(restaurant, m.person))}
            >
              {w.removeMember}
            </Button>
          </li>
        ))}
      </ul>
      <form
        className="space-y-3 rounded-xl border border-dashed border-border p-4"
        onSubmit={async (e) => {
          e.preventDefault();
          const done = await act(() => invite(restaurant, fresh));
          if (done) {
            setResult(w.invited[done.account]);
            setFresh({ ...fresh, name: "", email: "" });
          }
        }}
      >
        <h2 className="font-medium">{w.inviteTitle}</h2>
        <div className="flex flex-wrap gap-3">
          {(
            [
              ["name", w.name, "text"],
              ["email", w.email, "email"],
            ] as const
          ).map(([key, label, type]) => (
            <label key={key} className="block min-w-48 flex-1">
              <span className="mb-1 block text-sm font-medium">{label}</span>
              <input
                type={type}
                required
                className={`${input} w-full`}
                disabled={locked}
                value={fresh[key]}
                onChange={(e) => setFresh({ ...fresh, [key]: e.target.value })}
              />
            </label>
          ))}
        </div>
        <div className="flex flex-wrap items-end gap-3">
          <label className="block">
            <span className="mb-1 block text-sm font-medium">{w.language}</span>
            <select
              className={input}
              disabled={locked}
              value={fresh.language}
              onChange={(e) =>
                setFresh({ ...fresh, language: e.target.value as Language })
              }
            >
              {[
                ["fr", "Français"],
                ["nl", "Nederlands"],
                ["en", "English"],
                ["de", "Deutsch"],
              ].map(([v, label]) => (
                <option key={v} value={v}>
                  {label}
                </option>
              ))}
            </select>
          </label>
          <label className="block">
            <span className="mb-1 block text-sm font-medium">{w.role}</span>
            <select
              className={input}
              disabled={locked}
              value={fresh.role}
              onChange={(e) =>
                setFresh({ ...fresh, role: e.target.value as Role })
              }
            >
              <option value="staff">{w.roleStaff}</option>
              <option value="manager">{w.roleManager}</option>
            </select>
          </label>
          <Button type="submit" size="lg" disabled={locked}>
            {w.invite}
          </Button>
        </div>
        {result && (
          <p role="status" className="text-sm text-emerald-700">
            {result}
          </p>
        )}
      </form>
      {/* An invitation says how it went itself. */}
      {!result && note}
    </div>
  );
}

/** The Paired Devices: pair a new one with a code, or remove one. */
export function DevicesSettings({ restaurant, gate, lang, w }: Props) {
  const get = useCallback(() => fetchDevices(restaurant), [restaurant]);
  const { data, failed, load } = useList(get);
  const { busy, save, note } = useSave(w, gate, "devices");
  const [name, setName] = useState("");
  const [code, setCode] = useState<{ code: string; expires_at: string } | null>(
    null,
  );

  if (failed) return <p role="alert">{w.error}</p>;
  if (!data) return <p className="text-muted-foreground">{w.loading}</p>;
  const locked = busy || gate.locked;

  return (
    <div className="space-y-8">
      <ul className="divide-y divide-border">
        {data.map((d: Device) => (
          <li
            key={d.id}
            aria-label={d.name}
            className={`flex flex-wrap items-center gap-3 py-3 ${d.revoked_at ? "opacity-60" : ""}`}
          >
            <div className="min-w-0 flex-1">
              <p className="font-medium">{d.name}</p>
              <p className="text-sm text-muted-foreground">
                {d.revoked_at
                  ? w.revokedOn(day(d.revoked_at, lang))
                  : `${w.pairedOn(day(d.paired_at, lang))} · ${w.lastSeen(when(d.last_seen_at, lang))}`}
              </p>
            </div>
            {!d.revoked_at && (
              <Button
                variant="ghost"
                className="text-destructive"
                disabled={locked}
                onClick={async () => {
                  if (
                    (await save(null, () => revokeDevice(restaurant, d.id))) !==
                    null
                  )
                    await load();
                }}
              >
                {w.revoke}
              </Button>
            )}
          </li>
        ))}
      </ul>
      <form
        className="space-y-3 rounded-xl border border-dashed border-border p-4"
        onSubmit={async (e) => {
          e.preventDefault();
          const made = await save(null, () =>
            startPairing(restaurant, name.trim()),
          );
          if (made) {
            setCode(made);
            setName("");
            await load();
          }
        }}
      >
        <h2 className="font-medium">{w.pairTablet}</h2>
        <div className="flex flex-wrap items-end gap-3">
          <label className="block min-w-48 flex-1">
            <span className="mb-1 block text-sm font-medium">
              {w.deviceName}
            </span>
            <input
              required
              className={`${input} w-full`}
              disabled={locked}
              value={name}
              onChange={(e) => setName(e.target.value)}
            />
          </label>
          <Button type="submit" size="lg" disabled={locked}>
            {w.pairTablet}
          </Button>
        </div>
        {code && (
          <div role="status" className="rounded-lg bg-muted p-4">
            <p>{w.pairCodeIs}</p>
            <p className="my-2 font-mono text-3xl font-semibold tracking-widest">
              {code.code}
            </p>
            <p className="text-sm text-muted-foreground">
              {w.pairCodeUntil(
                new Date(code.expires_at).toLocaleTimeString(locale(lang), {
                  timeStyle: "short",
                }),
              )}
            </p>
          </div>
        )}
      </form>
      {note}
    </div>
  );
}

/** Which emails the Restaurant gets, and where (D45). */
export function EmailsSettings({ restaurant, gate, w }: Props) {
  const [e, setE] = useState<Emails | null>(null);
  const [failed, setFailed] = useState(false);
  const { busy, save, note } = useSave(w, gate, "emails");

  useEffect(() => {
    let current = true;
    fetchEmails(restaurant).then(
      (found) => current && setE(takeDraft<Emails>("emails") ?? found),
      () => current && setFailed(true),
    );
    return () => {
      current = false;
    };
  }, [restaurant]);

  if (failed) return <p role="alert">{w.error}</p>;
  if (!e) return <p className="text-muted-foreground">{w.loading}</p>;
  const locked = gate.locked;
  const tick = (key: Exclude<keyof Emails, "email">, label: string) => (
    <label className="flex items-center gap-2 py-2">
      <input
        type="checkbox"
        className="size-5"
        checked={e[key]}
        disabled={locked}
        onChange={(ev) => setE({ ...e, [key]: ev.target.checked })}
      />
      {label}
    </label>
  );

  return (
    <form
      className="space-y-2"
      onSubmit={async (ev) => {
        ev.preventDefault();
        const sent = { ...e, email: e.email?.trim() || null };
        const saved = await save(sent, () => changeEmails(restaurant, sent));
        if (saved) setE(saved);
      }}
    >
      <Field label={w.emailsTo} hint={w.emailsToHint}>
        <input
          type="email"
          aria-label={w.emailsTo}
          className={`${input} w-80 max-w-full`}
          disabled={locked}
          value={e.email ?? ""}
          onChange={(ev) => setE({ ...e, email: ev.target.value })}
        />
      </Field>
      {tick("new_bookings", w.emailNew)}
      {tick("changes", w.emailChanges)}
      {tick("cancellations", w.emailCancellations)}
      {tick("morning_summary", w.emailSummary)}
      <p className="text-sm text-muted-foreground">{w.emailsAlways}</p>
      <div className="flex flex-wrap items-center gap-3 pt-4">
        <Button type="submit" size="lg" disabled={busy || locked}>
          {w.save}
        </Button>
        {note}
      </div>
    </form>
  );
}

/** The Audit Log, newest first, fifty at a time. Reading needs no confirmation. */
export function AuditLogView({ restaurant, lang, w }: Props) {
  const [entries, setEntries] = useState<AuditEntry[] | null>(null);
  const [names, setNames] = useState<Record<string, string>>({});
  const [more, setMore] = useState(false);
  const [failed, setFailed] = useState(false);

  const shown = (found: AuditEntry[], old: AuditEntry[] = []) => {
    setEntries([...old, ...found]);
    setMore(found.length === 50);
  };
  useEffect(() => {
    let current = true;
    auditLog(restaurant).then(
      (found) => current && shown(found),
      () => current && setFailed(true),
    );
    // Tablets are named in the log by their id: look their names up.
    fetchDevices(restaurant).then(
      (ds) =>
        current && setNames(Object.fromEntries(ds.map((d) => [d.id, d.name]))),
      () => {},
    );
    return () => {
      current = false;
    };
  }, [restaurant]);

  if (failed) return <p role="alert">{w.error}</p>;
  if (!entries) return <p className="text-muted-foreground">{w.loading}</p>;
  const by = (e: AuditEntry) => {
    switch (e.by.kind) {
      case "member":
        return e.by.name ?? w.formerMember;
      case "agency":
        return w.byAgency;
      case "paired_device":
        return w.byDevice(names[e.by.device] ?? "?");
      case "tablr":
        return w.byTablr;
    }
  };

  return (
    <div>
      <ul className="divide-y divide-border">
        {entries.map((e) => (
          <li key={e.id} className="flex flex-wrap gap-x-3 py-2">
            <span className="w-40 text-sm text-muted-foreground tabular-nums">
              {when(e.at, lang)}
            </span>
            <span className="font-medium">
              {w.actions[e.action] ?? e.action}
            </span>
            <span className="text-muted-foreground">{by(e)}</span>
          </li>
        ))}
      </ul>
      {more && (
        <Button
          variant="outline"
          className="mt-4"
          onClick={() =>
            auditLog(restaurant, entries[entries.length - 1].id).then(
              (found) => shown(found, entries),
              () => setFailed(true),
            )
          }
        >
          {w.loadMore}
        </Button>
      )}
    </div>
  );
}
