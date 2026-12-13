// Copied into a temporary desktop bundle only. Interact with React controls;
// never call application commands from this probe or stub the IPC transport.
(async () => {
  const app = await window.__TAURI_INTERNALS__.invoke("plugin:app|identifier");
  if (app !== "CI_IDENTIFIER" || !/^com\.ohmyworkpanel\.ci[a-f0-9]{24}$/.test(app)) return;

  const fire = () => {
    const root = document.querySelector(".desktop-setup");
    if (!root) return false;
    const button = label => [...root.querySelectorAll("button")]
      .find(item => item.innerText.trim() === label && !item.disabled);
    const submit = button("创建管理员");
    if (submit) {
      const password = Array.from(crypto.getRandomValues(new Uint8Array(24)), b => b.toString(16).padStart(2, "0")).join("");
      for (const [field, value] of Object.entries({ username: "native_ci", password, confirm: password })) {
        const input = root.querySelector('input[name="' + field + '"]');
        input.value = value;
        input.dispatchEvent(new Event("input", { bubbles: true }));
      }
      submit.click();
      return true;
    }
    const skip = button("跳过初始化");
    const tools = root.querySelectorAll(".desktop-setup-tools > li");
    if (skip && tools.length > 1 && tools[0].innerText.includes("已检测到") && root.innerText.includes("native_ci")) {
      skip.click();
      return true;
    }
    const resume = button("继续配置");
    if (resume && root.innerText.includes("工作台暂无可用成员")) {
      resume.click();
      return true;
    }
    return false;
  };

  // A single action per window. Only a new process can advance to the next step.
  const timer = setInterval(() => {
    if (fire()) clearInterval(timer);
  }, 100);
})();
