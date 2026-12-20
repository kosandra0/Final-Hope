import { useSyncExternalStore } from "react";

const subscribe = (changed: () => void) => {
  document.addEventListener("visibilitychange", changed);
  return () => document.removeEventListener("visibilitychange", changed);
};

/** False while the window is minimised or another app covers the screen. Nothing counts as read then. */
export const useVisible = () => useSyncExternalStore(subscribe, () => !document.hidden);
