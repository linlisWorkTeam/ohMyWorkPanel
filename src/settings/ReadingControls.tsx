import { sendKeyHint, type SendKeyMode } from "../chat/sendKey";
import { useTheme } from "../theme";
import "./reading.css";

export function ReadingControls() {
  const { reading, setReading } = useTheme();
  return (
    <div className="reading-controls">
      <label>字号
        <select value={reading.size} onChange={event => {
          const size = event.target.value;
          if (size === "small" || size === "regular" || size === "large") setReading({ ...reading, size });
        }}>
          <option value="small">小</option>
          <option value="regular">标准</option>
          <option value="large">大</option>
        </select>
      </label>
      <label>界面密度
        <select value={reading.density} onChange={event => {
          const density = event.target.value;
          if (density === "compact" || density === "comfortable") setReading({ ...reading, density });
        }}>
          <option value="comfortable">舒适</option>
          <option value="compact">紧凑</option>
        </select>
      </label>
    </div>
  );
}

export function SendKeyChoices({ sendKeyMode, onSendKeyModeChange }: {
  sendKeyMode: SendKeyMode;
  onSendKeyModeChange: (mode: SendKeyMode) => void;
}) {
  return (
    <div className="settings-radios" role="radiogroup" aria-label="发送键">
      {(["enter", "ctrlEnter"] as SendKeyMode[]).map((mode) => (
        <label key={mode} className={`settings-radio${sendKeyMode === mode ? " is-active" : ""}`}>
          <input
            type="radio"
            name="send-key"
            checked={sendKeyMode === mode}
            onChange={() => onSendKeyModeChange(mode)}
          />
          <span>{mode === "enter" ? "Enter 发送" : "Ctrl/⌘+Enter 发送"}</span>
          <small>{sendKeyHint(mode)}</small>
        </label>
      ))}
    </div>
  );
}
