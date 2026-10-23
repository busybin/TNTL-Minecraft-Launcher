/**
 * Tiny message table. A string key is looked up in the active locale and falls
 * back to English; `{name}` placeholders are replaced from `values`.
 */
import { ref } from "vue";
import en from "./locales/en";
import zh from "./locales/zh-CN";

export type Locale = "en" | "zh-CN";

export const LOCALES: Locale[] = ["en", "zh-CN"];

const tables: Record<Locale, Record<string, string>> = { en, "zh-CN": zh };

const LOCALE_KEY = "tntl.locale";
/** The key used before the rename; read once so the choice survives. */
const LEGACY_LOCALE_KEY = "tnt.locale";

function stored(): Locale {
  try {
    const saved = localStorage.getItem(LOCALE_KEY) ?? localStorage.getItem(LEGACY_LOCALE_KEY);
    return saved === "zh-CN" ? "zh-CN" : "en";
  } catch {
    return "en";
  }
}

export const locale = ref<Locale>(stored());

export function setLocale(next: Locale) {
  locale.value = next;
  document.documentElement.lang = next;
  try {
    localStorage.setItem(LOCALE_KEY, next);
  } catch {
    // Storage can be unavailable; the session still uses `next`.
  }
}

export function t(key: string, values?: Record<string, string | number>): string {
  let text = tables[locale.value]?.[key] ?? tables.en[key] ?? key;
  if (values) {
    for (const [name, value] of Object.entries(values)) {
      text = text.replaceAll(`{${name}}`, String(value));
    }
  }
  return text;
}
