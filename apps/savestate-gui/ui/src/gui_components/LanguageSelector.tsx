// LanguageSelector.tsx — the language choice of the settings panel (3.x
// gui_components/language_selector.py): LanguageButton (flag + code) and
// LanguageSelector (full-window panel with a search box and one tile per
// language). The flags are drawn in code as in 3.x, here as SVG.

import { useEffect, useId, useMemo, useRef, useState, type ReactNode } from "react";
import { AUTO, LANGUAGE_ENGLISH_NAMES, LANGUAGE_NAMES, LANGUAGES, detectSystemLanguage, tr } from "../common/i18n";
import { useLayer } from "../controller/layers";

/** Flags are drawn on a 96 x 64 grid (width / height = 1.5, as 3.x). */
const W = 96;
const H = 64;

/** A five-pointed star; `rotation` is the direction of one point (radians). */
function star(cx: number, cy: number, radius: number, rotation: number): string {
  const points: string[] = [];
  for (let i = 0; i < 10; i += 1) {
    const r = i % 2 === 0 ? radius : radius * 0.382;
    const angle = rotation + (i * Math.PI) / 5;
    points.push(`${(cx + r * Math.cos(angle)).toFixed(2)},${(cy + r * Math.sin(angle)).toFixed(2)}`);
  }
  return points.join(" ");
}

function bands(colors: string[], vertical: boolean): ReactNode {
  const size = (vertical ? W : H) / colors.length;
  return colors.map((color, index) =>
    vertical ? (
      <rect key={color + index} x={index * size} y={0} width={size + 1} height={H} fill={color} />
    ) : (
      <rect key={color + index} x={0} y={index * size} width={W} height={size + 1} fill={color} />
    ),
  );
}

function china(): ReactNode {
  const unit = H / 20; // The flag is designed on a 30 x 20 grid
  const [bigX, bigY] = [5 * unit, 5 * unit];
  return (
    <>
      <rect width={W} height={H} fill="#DE2910" />
      <polygon points={star(bigX, bigY, 3 * unit, -Math.PI / 2)} fill="#FFDE00" />
      {[
        [10, 2],
        [12, 4],
        [12, 7],
        [10, 9],
      ].map(([gx, gy]) => {
        const [x, y] = [gx * unit, gy * unit];
        // Every small star points towards the big one
        return <polygon key={`${gx}-${gy}`} points={star(x, y, unit, Math.atan2(bigY - y, bigX - x))} fill="#FFDE00" />;
      })}
    </>
  );
}

function unitedKingdom(): ReactNode {
  const cross = (thickness: number, color: string) => (
    <>
      <rect x={0} y={H / 2 - thickness / 2} width={W} height={thickness} fill={color} />
      <rect x={W / 2 - thickness / 2} y={0} width={thickness} height={H} fill={color} />
    </>
  );
  return (
    <>
      <rect width={W} height={H} fill="#012169" />
      {(
        [
          ["#FFFFFF", H * 0.2],
          ["#C8102E", H * 0.07],
        ] as const
      ).map(([color, width]) => (
        <path key={color} d={`M0 0 L${W} ${H} M${W} 0 L0 ${H}`} stroke={color} strokeWidth={width} />
      ))}
      {cross(H / 3, "#FFFFFF")}
      {cross(H / 5, "#C8102E")}
    </>
  );
}

function globe(): ReactNode {
  const radius = H * 0.38;
  const [cx, cy] = [W / 2, H / 2];
  const half = radius * Math.sqrt(1 - 0.25);
  return (
    <>
      <rect width={W} height={H} fill="#1E2A38" />
      <g fill="none" stroke="#9ECBFF" strokeWidth={Math.max(1, H * 0.04)}>
        <circle cx={cx} cy={cy} r={radius} />
        <ellipse cx={cx} cy={cy} rx={radius * 0.45} ry={radius} />
        <path d={`M${cx - radius} ${cy} H${cx + radius}`} />
        <path d={`M${cx - half} ${cy - radius / 2} H${cx + half} M${cx - half} ${cy + radius / 2} H${cx + half}`} />
      </g>
    </>
  );
}

const FLAGS: Record<string, () => ReactNode> = {
  en: unitedKingdom,
  it: () => bands(["#009246", "#FFFFFF", "#CE2B37"], true),
  de: () => bands(["#000000", "#DD0000", "#FFCE00"], false),
  fr: () => bands(["#002654", "#FFFFFF", "#CE1126"], true),
  // Red, yellow, red; the yellow band is twice as tall. No coat of arms.
  es: () => (
    <>
      <rect width={W} height={H} fill="#AA151B" />
      <rect y={H / 4} width={W} height={H / 2} fill="#F1BF00" />
    </>
  ),
  // Green field, yellow diamond, blue circle. No stars, no motto.
  pt: () => (
    <>
      <rect width={W} height={H} fill="#009C3B" />
      <polygon points={`${W / 2},${H * 0.12} ${W - W * 0.085},${H / 2} ${W / 2},${H - H * 0.12} ${W * 0.085},${H / 2}`} fill="#FFDF00" />
      <circle cx={W / 2} cy={H / 2} r={H * 0.25} fill="#002776" />
    </>
  ),
  ru: () => bands(["#FFFFFF", "#0039A6", "#D52B1E"], false),
  ja: () => (
    <>
      <rect width={W} height={H} fill="#FFFFFF" />
      <circle cx={W / 2} cy={H / 2} r={H * 0.3} fill="#BC002D" />
    </>
  ),
  zh_CN: china,
  [AUTO]: globe,
};

/** The flag of `code` with rounded corners and a thin grey outline. */
export function Flag({ code, width }: { code: string; width: number }) {
  const clip = `flag-clip-${useId().replace(/[^a-zA-Z0-9_-]/g, "")}`;
  const corner = H * 0.12;
  return (
    <svg className="flag" width={width} height={(width * H) / W} viewBox={`0 0 ${W} ${H}`} aria-hidden="true">
      <clipPath id={clip}>
        <rect width={W} height={H} rx={corner} />
      </clipPath>
      <g clipPath={`url(#${clip})`}>{(FLAGS[code] ?? globe)()}</g>
      <rect
        x={0.5}
        y={0.5}
        width={W - 1}
        height={H - 1}
        rx={corner}
        fill="none"
        stroke="rgba(128, 128, 128, 0.55)"
        vectorEffect="non-scaling-stroke"
      />
    </svg>
  );
}

/** Two letters for the button: "it" → "IT", "zh_CN" → "ZH". */
export function shortLabel(code: string): string {
  return code.split("_")[0].toUpperCase();
}

/** The small button of the settings panel: flag and code of the language in use. */
export function LanguageButton({ language, onClick }: { language: string; onClick: () => void }) {
  return (
    <button type="button" className="panel-button language-button" title={tr("Language")} onClick={onClick}>
      <Flag code={language} width={21} />
      <span>{shortLabel(language)}</span>
    </button>
  );
}

interface Tile {
  code: string;
  title: string;
  subtitle: string;
  search: string;
}

/** Covers the whole window. `onChoose` gets a language code or "auto". */
export function LanguageSelector({
  savedChoice,
  atOnce = false,
  onChoose,
  onClose,
}: {
  savedChoice: string;
  /** The first launch uses the language at once. */
  atOnce?: boolean;
  onChoose: (code: string) => void;
  onClose: () => void;
}) {
  const [wanted, setWanted] = useState("");
  const search = useRef<HTMLInputElement>(null);
  const page = useRef<HTMLDivElement>(null);
  useLayer(page);
  const tiles = useMemo<Tile[]>(() => {
    const system = detectSystemLanguage(navigator.languages ?? [navigator.language]);
    const all: Tile[] = [
      {
        code: AUTO,
        title: tr("Automatic"),
        subtitle: tr("System language: {0}", LANGUAGE_NAMES[system]),
        search: "",
      },
      ...LANGUAGES.map((code) => {
        const english = LANGUAGE_ENGLISH_NAMES[code] ?? "";
        const native = LANGUAGE_NAMES[code] ?? code;
        return { code, title: native, subtitle: english !== native ? english : "", search: "" };
      }),
    ];
    return all.map((tile) => ({
      ...tile,
      search: `${tile.title} ${tile.subtitle} ${LANGUAGE_ENGLISH_NAMES[tile.code] ?? ""} ${tile.code}`.toLowerCase(),
    }));
  }, []);
  const visible = tiles.filter((tile) => tile.search.includes(wanted.trim().toLowerCase()));

  useEffect(() => {
    search.current?.focus();
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        event.stopPropagation();
        onClose();
      }
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [onClose]);

  return (
    <div ref={page} className="language-selector" role="dialog" aria-label={tr("Choose your language")}>
      <div className="language-top">
        <button type="button" className="language-close" title={tr("Close")} onClick={onClose}>
          ✕
        </button>
      </div>
      <div className="language-title">{tr("Choose your language")}</div>
      <input
        ref={search}
        className="language-search"
        placeholder={tr("Search language...")}
        value={wanted}
        onChange={(event) => setWanted(event.target.value)}
        onKeyDown={(event) => {
          if (event.key === "Enter" && visible[0]) onChoose(visible[0].code);
        }}
      />
      <div className="language-tiles">
        <div className="language-grid">
          {visible.map((tile) => (
            <button
              key={tile.code}
              type="button"
              className={`language-tile ${tile.code === savedChoice ? "current" : ""}`}
              onClick={() => onChoose(tile.code)}
            >
              <Flag code={tile.code} width={96} />
              <span className="language-tile-title">{tile.title}</span>
              {tile.subtitle && <span className="language-tile-subtitle">{tile.subtitle}</span>}
            </button>
          ))}
        </div>
      </div>
      {visible.length === 0 && <div className="language-hint">{tr("No language found.")}</div>}
      {!atOnce && <div className="language-hint">{tr("The new language is used the next time SaveState starts.")}</div>}
    </div>
  );
}
