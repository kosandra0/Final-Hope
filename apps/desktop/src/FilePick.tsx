import { sizeText } from "./Files";

/**
 * A file chooser in the app's own look. The real file input stays in place, unseen but
 * focusable, so the system picker, the keyboard and screen readers work as before.
 */
export function FilePick(props: {
  id: string;
  label: string;
  file: File | undefined;
  accept?: string;
  disabled?: boolean;
  onChoose: (file: File | undefined) => void;
}) {
  return (
    <div className="file-pick">
      <span className="file-pick-title" aria-hidden="true">{props.label}</span>
      <input
        id={props.id}
        className="file-pick-input"
        type="file"
        aria-label={props.label}
        accept={props.accept}
        disabled={props.disabled}
        onChange={(event) => props.onChoose(event.target.files?.[0])}
      />
      <label htmlFor={props.id} className="file-pick-box" aria-hidden="true">
        <span className="file-pick-button">{props.file ? "Choose another" : "Choose a file"}</span>
        <span className="file-pick-name">{props.file ? `${props.file.name} · ${sizeText(props.file.size)}` : "Nothing chosen yet"}</span>
      </label>
    </div>
  );
}
