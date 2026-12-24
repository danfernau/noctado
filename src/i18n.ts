export type Language = "de" | "en";

let language: Language = "de";

/** Set before anything is drawn. Everything reads it anew on the next render. */
export function setLanguage(l: Language) {
  language = l;
  if (typeof document !== "undefined") document.documentElement.lang = l;
}

/** Both texts side by side where they are used. */
export const t = <T>(de: T, en: T): T => (language === "en" ? en : de);

/** For dates and numbers. British: day before month, 24 hours. */
export const locale = () => t("de", "en-GB");

export const quoted = (s: string) => t(`„${s}“`, `“${s}”`);
