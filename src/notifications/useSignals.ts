import { useEffect, useRef, useState } from "react";
import type { Alarm } from "./alarms";
import { createChime } from "./chime";
import { signalDesktop } from "./system";
import { createSignals } from "./signals";

export function useSignals(alarms: Alarm[], sampled: boolean) {
  const audio = useRef<ReturnType<typeof createChime> | null>(null);
  const [signals] = useState(() => createSignals(() => {
    void signalDesktop();
    audio.current?.play();
  }));

  useEffect(() => {
    const chime = createChime();
    audio.current = chime;
    function activate(event: Event) {
      if (event.isTrusted) chime.unlock();
    }
    window.addEventListener("keydown", activate, true);
    window.addEventListener("pointerup", activate, true);
    return () => {
      window.removeEventListener("keydown", activate, true);
      window.removeEventListener("pointerup", activate, true);
      audio.current = null;
      chime.dispose();
    };
  }, []);

  useEffect(() => {
    if (sampled) signals.resources(alarms);
  }, [signals, alarms, sampled]);

  return signals.tasks;
}
