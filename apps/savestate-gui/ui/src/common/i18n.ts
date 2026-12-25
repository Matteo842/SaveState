// i18n.ts — translations, as common/i18n.py in 3.x.
//
// The 3.x files lang/<code>.json are read directly (key = English text):
// one copy for 3.x and 4.0. i18next holds them; tr() adds the 3.x
// placeholders {0}, {1}, ... A missing or broken translation falls back to
// the English text. The language is chosen once at start (as 3.x: a change
// in the settings applies at the next start).

import i18next from "i18next";

/** Languages with a lang/<code>.json file (LANGUAGES in common/i18n.py). */
export const LANGUAGES = ["en", "it", "de", "fr", "es", "pt", "ru", "ja", "zh_CN"] as const;
export const ENGLISH = "en";
export const AUTO = "auto";

/** Each language in its own words (LANGUAGES in common/i18n.py). */
export const LANGUAGE_NAMES: Record<string, string> = {
  en: "English",
  it: "Italiano",
  de: "Deutsch",
  fr: "Français",
  es: "Español",
  pt: "Português (Brasil)",
  ru: "Русский",
  ja: "日本語",
  zh_CN: "简体中文",
};

/** The same names in English, for the search box (LANGUAGE_ENGLISH_NAMES). */
export const LANGUAGE_ENGLISH_NAMES: Record<string, string> = {
  en: "English",
  it: "Italian",
  de: "German",
  fr: "French",
  es: "Spanish",
  pt: "Portuguese (Brazil)",
  ru: "Russian",
  ja: "Japanese",
  zh_CN: "Chinese (Simplified)",
};

/** Each lang/*.json is loaded only when its language is used. */
const files = import.meta.glob<Record<string, string>>("@lang/*.json", { import: "default" });

/** "{0} of {1}" + ["3", "5"] → "3 of 5". Unknown placeholders stay as they are. */
export function format(text: string, args: readonly unknown[]): string {
  return text.replace(/\{(\d+)\}/g, (whole, index: string) => {
    const value = args[Number(index)];
    return value === undefined ? whole : String(value);
  });
}

/** Number of {n} placeholders the text needs (the highest index + 1). */
function placeholders(text: string): number {
  let count = 0;
  for (const match of text.matchAll(/\{(\d+)\}/g)) {
    count = Math.max(count, Number(match[1]) + 1);
  }
  return count;
}

/**
 * The text in the current language. Values that change at run time go
 * where the text has {0}, {1}, ...:  tr("Profile '{0}' deleted.", name)
 */
export function tr(text: string, ...args: unknown[]): string {
  const translated = i18next.isInitialized ? i18next.t(text, { defaultValue: text }) : text;
  // A translation with a wrong placeholder falls back to English (as 3.x).
  const usable = translated && placeholders(translated) <= Math.max(args.length, placeholders(text));
  return format(usable ? translated : text, args);
}

/** tr() with the singular or plural text picked from count ({0} = count). */
export function trn(singular: string, plural: string, count: number, ...args: unknown[]): string {
  return tr(count === 1 ? singular : plural, count, ...args);
}

/** Port of match_language(): a system locale ("it-IT", "zh-Hans-CN") → our code, or null. */
export function matchLanguage(locale: string): string | null {
  const parts = locale.replace(/_/g, "-").toLowerCase().split("-");
  const primary = parts[0];
  if (primary === "zh") {
    // Only Simplified Chinese exists: Traditional Chinese keeps English.
    if (parts.includes("hant") || parts.some((part) => ["tw", "hk", "mo"].includes(part))) {
      return null;
    }
    return "zh_CN";
  }
  return LANGUAGES.find((code) => code.split("_")[0].toLowerCase() === primary) ?? null;
}

/** Port of detect_system_language(): the first system language we have. */
export function detectSystemLanguage(locales: readonly string[]): string {
  for (const locale of locales) {
    const code = matchLanguage(locale);
    if (code) return code;
    if (locale.toLowerCase().startsWith("zh")) continue;
  }
  return ENGLISH;
}

/** The setting ("auto" or a code) → the language to use. */
export function resolveLanguage(setting: string, locales: readonly string[]): string {
  if (setting && setting !== AUTO && (LANGUAGES as readonly string[]).includes(setting)) {
    return setting;
  }
  return detectSystemLanguage(locales);
}

/** The words of `code` (empty for English or a file that cannot be read). */
async function loadTranslation(code: string): Promise<Record<string, string>> {
  if (code === ENGLISH) return {};
  const load = Object.entries(files).find(([path]) => path.endsWith(`/${code}.json`))?.[1];
  if (!load) return {};
  try {
    return await load();
  } catch (error) {
    console.warn(`i18n: cannot load ${code}`, error);
    return {};
  }
}

/** Port of tr_for(): `text` in another language than the current one (the
 *  "used at the next start" message is written in the language just chosen). */
export async function trFor(code: string, text: string, ...args: unknown[]): Promise<string> {
  const translated = (await loadTranslation(code))[text];
  const usable = translated && placeholders(translated) <= Math.max(args.length, placeholders(text));
  return format(usable ? translated : text, args);
}

/** Loads the language and gets tr() ready. Call before the first render. */
export async function initLanguage(setting: string): Promise<string> {
  const code = resolveLanguage(setting, navigator.languages ?? [navigator.language]);
  const translation = await loadTranslation(code);
  await i18next.init({
    lng: code,
    resources: { [code]: { translation } },
    // Keys are English sentences: "." and ":" are text, not separators.
    keySeparator: false,
    nsSeparator: false,
    interpolation: { escapeValue: false },
    returnEmptyString: false,
    fallbackLng: false,
  });
  document.documentElement.lang = code.replace("_", "-");
  return code;
}

export function currentLanguage(): string {
  return i18next.language ?? ENGLISH;
}
