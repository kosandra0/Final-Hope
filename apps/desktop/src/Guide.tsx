import { useState } from "react";

/** Each step can be read in a few seconds. */
const STEPS = [
  {
    title: "Your name is yours, but not proof",
    text: "Others see your username. Someone else could choose the same one, so compare safety numbers with a person once, face to face or in a call.",
  },
  {
    title: "Turn on a connection",
    text: "On the Dashboard, turn on local Wi-Fi if you share a router, Bluetooth if you are in the same room, or the internet if you are far apart. Do the same on the other device.",
  },
  {
    title: "Add the person, then write",
    text: "People nearby appear under Connected now. For someone far away, exchange codes on the Dashboard. You can write to a contact who is away: the message waits on this device.",
  },
  {
    title: "What the words under a message mean",
    text: "Waiting means it is still here. Carried means another device took it along. Delivered means their device has it, not that they read it.",
  },
  {
    title: "Contacts can carry messages",
    text: "If you and your contacts turn on Carry messages in Settings, sealed messages can pass through up to three devices to reach someone out of range. Those devices can't read them.",
  },
  {
    title: "Emergency alerts reach only your contacts",
    text: "An alert goes to every contact this device can reach. It doesn't call the police, an ambulance or any other service.",
  },
];

export function Guide(props: { close: () => void }) {
  const [at, setAt] = useState(0);
  const step = STEPS[at]!;
  return (
    <section className="guide" aria-labelledby="guide">
      <h2 id="guide">{step.title}</h2>
      <p aria-live="polite">{step.text}</p>
      <div className="actions">
        {at > 0 && <button onClick={() => setAt(at - 1)}>Back</button>}
        {at < STEPS.length - 1 && <button className="main" onClick={() => setAt(at + 1)}>Next</button>}
        <button className={at === STEPS.length - 1 ? "main" : undefined} onClick={props.close}>
          {at === STEPS.length - 1 ? "Done" : "Close guide"}
        </button>
        <span className="muted">{at + 1} of {STEPS.length}</span>
      </div>
    </section>
  );
}
