import { useEffect, useState } from "react";
import { Button } from "@tablr/ui/components/button";
import { ApiError, logOut, pair, session, type Session } from "./api";
import { DayView } from "./Day";
import { SECTIONS, Settings, type Section } from "./Settings";
import { chooseLanguage, words, type Language } from "./i18n";

/** Where a person's last chosen Restaurant is remembered. */
const CHOSEN_KEY = "tablr.restaurant";

/** Finds out who is using the app, then shows the day, or how to start. */
export function App() {
  const [state, setState] = useState<
    { s: "loading" } | { s: "error" } | { s: "ready"; session: Session | null }
  >({ s: "loading" });
  const [attempt, setAttempt] = useState(0);

  useEffect(() => {
    let current = true;
    session().then(
      (found) => current && setState({ s: "ready", session: found }),
      () => current && setState({ s: "error" }),
    );
    return () => {
      current = false;
    };
  }, [attempt]);

  const lang: Language = chooseLanguage(
    state.s === "ready" && state.session?.kind === "person"
      ? state.session.me.language
      : navigator.language,
  );
  const w = words[lang];

  if (state.s === "loading") return <Centered>{w.loading}</Centered>;
  if (state.s === "error")
    return (
      <Centered>
        <p>{w.error}</p>
        <Button className="mt-4" onClick={() => setAttempt((a) => a + 1)}>
          {w.retry}
        </Button>
      </Centered>
    );
  if (!state.session)
    return (
      <Start
        lang={lang}
        onPaired={(s) => setState({ s: "ready", session: s })}
      />
    );
  if (state.session.kind === "device")
    return <DayView lang={lang} restaurant={state.session.restaurant} />;
  return <PersonDay lang={lang} session={state.session} />;
}

function PersonDay({
  lang,
  session,
}: {
  lang: Language;
  session: Extract<Session, { kind: "person" }>;
}) {
  const w = words[lang];
  const restaurants = session.me.restaurants;
  const [chosen, setChosen] = useState(() => {
    const remembered = localStorage.getItem(CHOSEN_KEY);
    return (
      restaurants.find((r) => r.id === remembered)?.id ?? restaurants[0]?.id
    );
  });
  const out = () => logOut().finally(() => location.assign("/"));
  // The open settings are in the address, so confirming who one is comes
  // back to them.
  const [settings, setSettings] = useState<Section | null>(() => {
    const s = new URLSearchParams(location.search).get("settings");
    return SECTIONS.find((x) => x === s) ?? null;
  });
  const showSettings = (s: Section | null) => {
    const url = new URL(location.href);
    if (s) url.searchParams.set("settings", s);
    else url.searchParams.delete("settings");
    history.replaceState(null, "", url);
    setSettings(s);
  };

  if (!chosen)
    return (
      <Centered>
        <p>{w.noRestaurant}</p>
        <Button className="mt-4" variant="outline" onClick={out}>
          {w.logOut}
        </Button>
      </Centered>
    );
  const choose = (id: string) => {
    localStorage.setItem(CHOSEN_KEY, id);
    setChosen(id);
  };
  const manager =
    session.me.agency ||
    restaurants.find((r) => r.id === chosen)?.role === "manager";
  if (manager && settings)
    return (
      <Settings
        key={chosen}
        restaurant={chosen}
        section={settings}
        confirmed={session.me.recently_confirmed}
        lang={lang}
        w={w}
        onSection={showSettings}
        onBack={() => showSettings(null)}
      />
    );
  return (
    <DayView
      onSettings={manager ? () => showSettings("rules") : undefined}
      key={chosen}
      lang={lang}
      restaurant={chosen}
      switcher={
        restaurants.length > 1 ? (
          <select
            aria-label={w.restaurant}
            className="h-9 rounded-md border border-input bg-background px-2 text-base"
            value={chosen}
            onChange={(e) => choose(e.target.value)}
          >
            {restaurants.map((r) => (
              <option key={r.id} value={r.id}>
                {r.name}
              </option>
            ))}
          </select>
        ) : null
      }
      onLogOut={out}
    />
  );
}

/** Nobody yet: a person logs in, or a tablet is paired with a code. */
function Start({
  lang,
  onPaired,
}: {
  lang: Language;
  onPaired: (s: Session) => void;
}) {
  const w = words[lang];
  const [code, setCode] = useState("");
  const [refused, setRefused] = useState(false);
  const [busy, setBusy] = useState(false);

  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    setBusy(true);
    setRefused(false);
    try {
      onPaired(await pair(code));
    } catch (err) {
      if (err instanceof ApiError && err.status < 500) setRefused(true);
      else throw err;
    } finally {
      setBusy(false);
    }
  };

  return (
    <Centered>
      <h1 className="mb-6 text-2xl font-semibold">{w.welcome}</h1>
      <section className="w-full rounded-xl bg-background p-6 text-left shadow-sm">
        <p className="mb-4 text-muted-foreground">{w.logInHint}</p>
        <a
          href="/auth/login?return_to=/"
          className="inline-flex h-10 items-center rounded-lg bg-primary px-4 font-medium text-primary-foreground"
        >
          {w.logIn}
        </a>
      </section>
      <form
        onSubmit={submit}
        className="mt-4 w-full rounded-xl bg-background p-6 text-left shadow-sm"
      >
        <h2 className="mb-1 font-semibold">{w.pairTitle}</h2>
        <p className="mb-4 text-muted-foreground">{w.pairHint}</p>
        <label className="mb-1 block text-sm font-medium" htmlFor="code">
          {w.pairCode}
        </label>
        <div className="flex gap-2">
          <input
            id="code"
            value={code}
            onChange={(e) => setCode(e.target.value)}
            autoComplete="off"
            autoCapitalize="characters"
            placeholder="K7Q4-M2XP"
            className="h-10 flex-1 rounded-md border border-input bg-background px-3 font-mono text-base uppercase"
          />
          <Button
            type="submit"
            size="lg"
            className="h-10"
            disabled={busy || !code.trim()}
          >
            {w.pair}
          </Button>
        </div>
        {refused && (
          <p role="alert" className="mt-2 text-sm text-destructive">
            {w.pairRefused}
          </p>
        )}
      </form>
    </Centered>
  );
}

function Centered({ children }: { children: React.ReactNode }) {
  return (
    <main className="mx-auto flex min-h-screen max-w-md flex-col items-center justify-center p-6 text-center">
      {children}
    </main>
  );
}
