import { useCallback, useEffect, useState } from "react";
import { Button } from "@tablr/ui/components/button";
import {
  addArea,
  addCombination,
  addTable,
  changeProfile,
  layout as fetchLayout,
  profile as fetchProfile,
  removeCombination,
  removeTable,
  resizeTable,
  type Layout,
  type Profile,
  type ProfileView,
  type Sizes,
} from "./api";
import { pick, type Language, type Words } from "./i18n";
import {
  Field,
  input,
  takeDraft,
  TranslatedInput,
  trimmed,
  useSave,
  type Gate,
} from "./settingsKit";

type Props = { restaurant: string; gate: Gate; lang: Language; w: Words };

/** Two numbers: the smallest and largest Party Size seated. */
function SizesInput({
  label,
  value,
  disabled,
  w,
  onChange,
}: {
  label: string;
  value: Sizes;
  disabled: boolean;
  w: Words;
  onChange: (s: Sizes) => void;
}) {
  const box = (part: keyof Sizes, text: string) => (
    <>
      <span className="text-muted-foreground">{text}</span>
      <input
        type="number"
        aria-label={`${label} ${text}`}
        className={`${input} w-20`}
        min={1}
        required
        disabled={disabled}
        value={value[part]}
        onChange={(e) => onChange({ ...value, [part]: Number(e.target.value) })}
      />
    </>
  );
  return (
    <span className="flex items-center gap-2">
      {box("min", w.fromPeople)}
      {box("max", w.toPeople)}
    </span>
  );
}

/** The Areas, their Tables and joined Tables; each change saves at once. */
export function LayoutSettings({ restaurant, gate, lang, w }: Props) {
  const [l, setL] = useState<Layout | null>(null);
  const [failed, setFailed] = useState(false);
  const { busy, save, note } = useSave(w, gate, "layout");
  const [areaName, setAreaName] = useState<Record<string, string>>({});

  const load = useCallback(
    () => fetchLayout(restaurant).then(setL, () => setFailed(true)),
    [restaurant],
  );
  useEffect(() => {
    load();
  }, [load]);

  if (failed) return <p role="alert">{w.error}</p>;
  if (!l) return <p className="text-muted-foreground">{w.loading}</p>;
  const act = async (action: () => Promise<unknown>) => {
    if ((await save(null, action)) !== null) await load();
  };
  const locked = busy || gate.locked;

  return (
    <div className="space-y-8">
      {l.areas.map((a) => (
        <AreaBlock
          key={a.id}
          name={pick(a.name, lang)}
          area={a.id}
          layout={l}
          locked={locked}
          w={w}
          act={act}
          restaurant={restaurant}
        />
      ))}
      <form
        className="space-y-3 rounded-xl border border-dashed border-border p-4"
        onSubmit={async (e) => {
          e.preventDefault();
          await act(() => addArea(restaurant, trimmed(areaName)));
          setAreaName({});
        }}
      >
        <TranslatedInput
          label={w.areaName}
          value={areaName}
          languages={l.languages}
          disabled={locked}
          required
          onChange={setAreaName}
        />
        <Button type="submit" variant="outline" disabled={locked}>
          {w.addArea}
        </Button>
      </form>
      {note}
    </div>
  );
}

function AreaBlock({
  name,
  area,
  layout: l,
  locked,
  w,
  act,
  restaurant,
}: {
  name: string;
  area: string;
  layout: Layout;
  locked: boolean;
  w: Words;
  act: (a: () => Promise<unknown>) => Promise<void>;
  restaurant: string;
}) {
  const tables = l.tables.filter((t) => t.area === area);
  const combinations = l.combinations.filter((c) => c.area === area);
  const [sizes, setSizes] = useState<Record<string, Sizes>>({});
  const [fresh, setFresh] = useState({ name: "", min: 2, max: 4 });
  const [joined, setJoined] = useState<string[]>([]);
  const [joinedSizes, setJoinedSizes] = useState<Sizes>({ min: 5, max: 8 });
  const tableName = (id: string) =>
    l.tables.find((t) => t.id === id)?.name ?? "?";

  return (
    <section aria-label={name} className="rounded-xl border border-border p-4">
      <h2 className="mb-3 text-lg font-semibold">{name}</h2>
      {tables.length === 0 && (
        <p className="text-muted-foreground">{w.noTables}</p>
      )}
      <ul className="divide-y divide-border">
        {tables.map((t) => {
          const s = sizes[t.id] ?? t.party_sizes;
          const changed =
            s.min !== t.party_sizes.min || s.max !== t.party_sizes.max;
          return (
            <li
              key={t.id}
              aria-label={t.name}
              className="flex flex-wrap items-center gap-3 py-2"
            >
              <label className="flex items-center gap-2">
                <input
                  type="checkbox"
                  className="size-5"
                  aria-label={`${w.joinTables}: ${t.name}`}
                  checked={joined.includes(t.id)}
                  disabled={locked}
                  onChange={(e) =>
                    setJoined(
                      e.target.checked
                        ? [...joined, t.id]
                        : joined.filter((j) => j !== t.id),
                    )
                  }
                />
                <span className="w-16 font-medium">{t.name}</span>
              </label>
              <SizesInput
                label={t.name}
                value={s}
                disabled={locked}
                w={w}
                onChange={(v) => setSizes({ ...sizes, [t.id]: v })}
              />
              {changed && (
                <Button
                  disabled={locked}
                  onClick={() => act(() => resizeTable(restaurant, t.id, s))}
                >
                  {w.save}
                </Button>
              )}
              <Button
                variant="ghost"
                className="ml-auto text-destructive"
                disabled={locked}
                onClick={() => act(() => removeTable(restaurant, t.id))}
              >
                {w.remove}
              </Button>
            </li>
          );
        })}
      </ul>
      <form
        className="mt-3 flex flex-wrap items-center gap-2"
        onSubmit={async (e) => {
          e.preventDefault();
          await act(() =>
            addTable(restaurant, area, fresh.name.trim(), {
              min: fresh.min,
              max: fresh.max,
            }),
          );
          setFresh({ ...fresh, name: "" });
        }}
      >
        <input
          aria-label={`${w.tableName} (${name})`}
          placeholder={w.tableName}
          className={`${input} w-24`}
          required
          disabled={locked}
          value={fresh.name}
          onChange={(e) => setFresh({ ...fresh, name: e.target.value })}
        />
        <SizesInput
          label={`${w.addTable} (${name})`}
          value={fresh}
          disabled={locked}
          w={w}
          onChange={(v) => setFresh({ ...fresh, ...v })}
        />
        <Button type="submit" variant="outline" disabled={locked}>
          {w.addTable}
        </Button>
      </form>

      <h3 className="mt-5 mb-2 font-medium">{w.combinations}</h3>
      <ul className="divide-y divide-border">
        {combinations.map((c) => (
          <li
            key={c.id}
            aria-label={c.name}
            className="flex items-center gap-3 py-2"
          >
            <span className="font-medium">{c.name}</span>
            <span className="text-muted-foreground">
              {c.tables.map(tableName).join(" + ")} ·{" "}
              {w.seats(c.party_sizes.min, c.party_sizes.max)}
            </span>
            <Button
              variant="ghost"
              className="ml-auto text-destructive"
              disabled={locked}
              onClick={() => act(() => removeCombination(restaurant, c.id))}
            >
              {w.remove}
            </Button>
          </li>
        ))}
      </ul>
      {joined.length < 2 ? (
        tables.length >= 2 && (
          <p className="mt-2 text-sm text-muted-foreground">
            {w.combinationHint}
          </p>
        )
      ) : (
        <div className="mt-2 flex flex-wrap items-center gap-2">
          <span className="font-medium">
            {joined.map(tableName).join(" + ")}
          </span>
          <SizesInput
            label={w.joinTables}
            value={joinedSizes}
            disabled={locked}
            w={w}
            onChange={setJoinedSizes}
          />
          <Button
            disabled={locked}
            onClick={async () => {
              await act(() =>
                addCombination(
                  restaurant,
                  joined.map(tableName).join("+"),
                  joined,
                  joinedSizes,
                ),
              );
              setJoined([]);
            }}
          >
            {w.joinTables}
          </Button>
        </div>
      )}
    </section>
  );
}

/** The Restaurant Profile, saved as a whole. */
export function ProfileSettings({ restaurant, gate, lang, w }: Props) {
  const [view, setView] = useState<ProfileView | null>(null);
  const [p, setP] = useState<Profile | null>(null);
  const [failed, setFailed] = useState(false);
  const { busy, save, note } = useSave(w, gate, "profile");
  // Typed as text, so a half-typed "50." stays; both or neither are saved.
  const [coords, setCoords] = useState({ latitude: "", longitude: "" });
  const show = (found: Profile) => {
    setP(found);
    setCoords({
      latitude: found.location?.latitude.toString() ?? "",
      longitude: found.location?.longitude.toString() ?? "",
    });
  };

  useEffect(() => {
    let current = true;
    fetchProfile(restaurant, lang).then(
      (found) => {
        if (!current) return;
        setView(found);
        show(takeDraft<Profile>("profile") ?? found.profile);
      },
      () => current && setFailed(true),
    );
    return () => {
      current = false;
    };
  }, [restaurant, lang]);

  if (failed) return <p role="alert">{w.error}</p>;
  if (!view || !p) return <p className="text-muted-foreground">{w.loading}</p>;
  const set = (patch: Partial<Profile>) => setP({ ...p, ...patch });
  const locked = gate.locked;
  const text = (
    label: string,
    value: string | null,
    onChange: (v: string | null) => void,
    type = "text",
  ) => (
    <label className="block min-w-48 flex-1">
      <span className="mb-1 block text-sm font-medium">{label}</span>
      <input
        type={type}
        className={`${input} w-full`}
        value={value ?? ""}
        disabled={locked}
        onChange={(e) => onChange(e.target.value || null)}
      />
    </label>
  );
  const ticks = (
    label: string,
    choices: { key: string; label: string }[],
    chosen: string[],
    onChange: (keys: string[]) => void,
    most?: number,
  ) => (
    <fieldset className="py-3">
      <legend className="mb-2 font-medium">{label}</legend>
      <div className="flex flex-wrap gap-x-4 gap-y-2">
        {choices.map((c) => {
          const on = chosen.includes(c.key);
          return (
            <label key={c.key} className="flex items-center gap-2">
              <input
                type="checkbox"
                className="size-5"
                checked={on}
                disabled={
                  locked || (!on && most !== undefined && chosen.length >= most)
                }
                onChange={() =>
                  onChange(
                    on ? chosen.filter((k) => k !== c.key) : [...chosen, c.key],
                  )
                }
              />
              {c.label}
            </label>
          );
        })}
      </div>
    </fieldset>
  );
  const address = p.address ?? {
    street: "",
    postcode: "",
    city: "",
    country: "BE",
  };
  const setAddress = (patch: Partial<typeof address>) => {
    const next = { ...address, ...patch };
    set({
      address: next.street || next.postcode || next.city ? next : null,
    });
  };
  const translated = (
    label: string,
    key:
      | "speciality"
      | "description"
      | "booking_note"
      | "confirmation_note"
      | "cancellation_policy",
    long = true,
  ) => (
    <div className="py-3">
      <TranslatedInput
        label={label}
        value={p[key]}
        languages={view.languages}
        disabled={locked}
        long={long}
        onChange={(v) => set({ [key]: v })}
      />
    </div>
  );

  return (
    <form
      className="divide-y divide-border"
      onSubmit={async (e) => {
        e.preventDefault();
        const lat = coords.latitude.trim().replace(",", ".");
        const lng = coords.longitude.trim().replace(",", ".");
        const sent: Profile = {
          ...p,
          location:
            lat && lng
              ? { latitude: Number(lat), longitude: Number(lng) }
              : null,
          speciality: trimmed(p.speciality),
          description: trimmed(p.description),
          booking_note: trimmed(p.booking_note),
          confirmation_note: trimmed(p.confirmation_note),
          cancellation_policy: trimmed(p.cancellation_policy),
        };
        const saved = await save(sent, () =>
          changeProfile(restaurant, lang, sent),
        );
        if (saved) {
          setView(saved);
          show(saved.profile);
        }
      }}
    >
      {ticks(
        w.cuisines,
        view.cuisines,
        p.cuisines,
        (k) => set({ cuisines: k }),
        3,
      )}
      {ticks(w.features, view.features, p.features, (k) =>
        set({ features: k }),
      )}
      <Field label={w.priceRange}>
        <select
          aria-label={w.priceRange}
          className={input}
          disabled={locked}
          value={p.price_range ?? ""}
          onChange={(e) =>
            set({
              price_range: e.target.value ? Number(e.target.value) : null,
            })
          }
        >
          <option value="">{w.notSaid}</option>
          {[1, 2, 3, 4].map((n) => (
            <option key={n} value={n}>
              {"€".repeat(n)}
            </option>
          ))}
        </select>
      </Field>
      {translated(w.speciality, "speciality", false)}
      {translated(w.description, "description")}
      <fieldset className="py-3">
        <legend className="mb-2 font-medium">{w.address}</legend>
        <div className="flex flex-wrap gap-3">
          {text(w.street, address.street, (v) =>
            setAddress({ street: v ?? "" }),
          )}
          {text(w.postcode, address.postcode, (v) =>
            setAddress({ postcode: v ?? "" }),
          )}
          {text(w.city, address.city, (v) => setAddress({ city: v ?? "" }))}
          <label className="block">
            <span className="mb-1 block text-sm font-medium">{w.country}</span>
            <select
              className={input}
              disabled={locked}
              value={address.country}
              onChange={(e) => setAddress({ country: e.target.value })}
            >
              {["BE", "NL", "LU", "FR", "DE"].map((c) => (
                <option key={c}>{c}</option>
              ))}
            </select>
          </label>
        </div>
        <div className="mt-3 flex flex-wrap gap-3">
          {(["latitude", "longitude"] as const).map((k) => (
            <label key={k} className="block">
              <span className="mb-1 block text-sm font-medium">{w[k]}</span>
              <input
                inputMode="decimal"
                className={`${input} w-40`}
                disabled={locked}
                value={coords[k]}
                onChange={(e) => setCoords({ ...coords, [k]: e.target.value })}
              />
            </label>
          ))}
        </div>
      </fieldset>
      <div className="flex flex-wrap gap-3 py-3">
        {text(w.phone, p.phone, (v) => set({ phone: v }), "tel")}
        {text(w.email, p.email, (v) => set({ email: v }), "email")}
        {text(w.website, p.website, (v) => set({ website: v }), "url")}
      </div>
      <label className="flex items-center gap-2 py-3">
        <input
          type="checkbox"
          className="size-5"
          checked={p.listed}
          disabled={locked}
          onChange={(e) => set({ listed: e.target.checked })}
        />
        {w.listed}
      </label>
      {translated(w.bookingNote, "booking_note")}
      {translated(w.confirmationNote, "confirmation_note")}
      {translated(w.cancellationPolicy, "cancellation_policy")}
      <div className="flex flex-wrap items-center gap-3 pt-4">
        <Button type="submit" size="lg" disabled={busy || locked}>
          {w.save}
        </Button>
        {note}
      </div>
    </form>
  );
}
