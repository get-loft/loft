import { useEffect, useState } from "react";
import { api, type Settings } from "../lib/api";
import { SETTINGS_SAVED } from "../pages/Settings";

/** A Settings → Navigation switch (the Simulator or Live view tab): null until the settings load, then kept current when Settings saves. */
export function useNavSetting(key: "show_simulator" | "show_live_view") {
  const [on, setOn] = useState<boolean | null>(null);
  useEffect(() => {
    api.settings().then((v) => setOn(!!v.settings[key])).catch(() => {});
    const onSaved = (e: Event) => setOn(!!(e as CustomEvent<Settings>).detail[key]);
    window.addEventListener(SETTINGS_SAVED, onSaved);
    return () => window.removeEventListener(SETTINGS_SAVED, onSaved);
  }, [key]);
  return on;
}
