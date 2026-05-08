import { browser } from "$app/environment";

export type Platform = "macos" | "linux" | "windows" | "other";

function detect(): Platform {
  if (!browser || typeof navigator === "undefined") return "other";
  const ua = navigator.userAgent.toLowerCase();
  const platform = (navigator.platform ?? "").toLowerCase();
  if (ua.includes("mac os x") || platform.startsWith("mac")) return "macos";
  if (ua.includes("linux") || platform.startsWith("linux")) return "linux";
  if (ua.includes("win") || platform.startsWith("win")) return "windows";
  return "other";
}

function createPlatform() {
  const value = detect();

  if (browser) {
    document.documentElement.classList.add(`platform-${value}`);
  }

  return {
    get value() {
      return value;
    },
    get isMac() {
      return value === "macos";
    },
    get isLinux() {
      return value === "linux";
    },
    get isWindows() {
      return value === "windows";
    },
  };
}

export const platform = createPlatform();
