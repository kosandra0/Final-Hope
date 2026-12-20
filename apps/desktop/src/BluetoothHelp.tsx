import { useEffect, useState } from "react";
import { api, type BluetoothNeed } from "./api";

const HELP: Record<BluetoothNeed, { text: string; action: string }> = {
  allow: { text: "Android has to allow this app to use nearby devices.", action: "Allow nearby devices" },
  turn_on: { text: "Bluetooth is turned off on this phone.", action: "Turn on the phone's Bluetooth" },
  allow_location: {
    text: "This Android version lets apps search for Bluetooth devices only with the location permission. FINAL-HOPE does not read your position for this. Without it, this phone can't find others, only be found.",
    action: "Allow searching",
  },
  turn_on_location: {
    text: "This Android version finds Bluetooth devices only while Location is turned on in the phone's settings.",
    action: "Open location settings",
  },
};

/** Says what stops the phone from finding others, and offers the next step. */
export function BluetoothHelp({ state }: { state: string }) {
  const [need, setNeed] = useState<BluetoothNeed | null>(null);
  useEffect(() => {
    if (state === "off") {
      setNeed(null);
      return;
    }
    // The person answers in Android's own windows, which tell the page nothing.
    const look = () => void api.bluetoothNeeds().then(setNeed, () => setNeed(null));
    look();
    const timer = setInterval(look, 2000);
    return () => clearInterval(timer);
  }, [state]);
  if (!need) return null;
  return (
    <div className="warning" role="status">
      <p>{HELP[need].text}</p>
      <button onClick={() => void api.fixBluetooth()}>{HELP[need].action}</button>
    </div>
  );
}
