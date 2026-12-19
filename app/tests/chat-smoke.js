// Injected into the test WebView only. Drive the rendered controls, never the host API.
window.addEventListener("DOMContentLoaded", async () => {
  const { dir, phase } = window.chatCheck;
  const finish = result => window.__TAURI_INTERNALS__.invoke("finish_chat_check", {result});
  const get = selector => document.querySelector(selector);
  const button = name => [...document.querySelectorAll("button")].find(el =>
    (el.getAttribute("aria-label") || el.textContent.trim()) === name && !el.disabled && el.offsetWidth);
  async function until(label, check) {
    for (let i = 0; i < 120; i++) {
      if (check()) return;
      if (get(".mc-alert")) throw new Error(label + ": " + get(".mc-alert").innerText);
      await new Promise(resolve => setTimeout(resolve, 85));
    }
    throw new Error("Timeout at " + label);
  }
  async function click(label) {
    await until(label, () => button(label));
    button(label).click();
  }
  function type(selector, value) {
    const el = get(selector);
    Object.getOwnPropertyDescriptor(Object.getPrototypeOf(el), "value").set.call(el, value);
    el.dispatchEvent(new Event(el.tagName === "SELECT" ? "change" : "input", {bubbles:true}));
  }
  const reply = text => [...document.querySelectorAll(".mc-log article.assistant > div")]
    .some(el => el.textContent === "reply " + text);
  try {
    await click("Chats");
    if (phase === "open") {
      await click("New chat");
      await until("profile", () => get(".mc-create option[value=hermes]"));
      type(".mc-create select", "hermes");
      type("#chatFolder", dir);
      await click("Start chat");
      await until("composer", () => get(".mc-compose textarea"));
      type(".mc-compose textarea", "wait");
      await click("Send");
      await until("first reply", () => reply("wait") && button("Cancel reply"));
      await window.__TAURI_INTERNALS__.invoke("observe_turn");
    } else {
      await until("session list", () => get(".mc-row"));
      get(".mc-row").click();
      await until("resumed transcript", () => reply("wait"));
      if (phase === "resume") {
        await window.__TAURI_INTERNALS__.invoke("observe_turn");
        await click("Cancel reply");
        await until("cancelled", () => get(".mc-log").innerText.includes("Reply cancelled"));
        type(".mc-compose textarea", "follow up");
        await click("Send");
        await until("subsequent reply", () => reply("follow up") && button("Close chat"));
      } else {
        await click("Close chat");
        await click("Close chat");
        await until("idle list", () => get(".mc-list .mc-empty") && !get(".mc-session"));
      }
    }
    if (document.documentElement.scrollWidth > innerWidth) throw new Error("Layout overflow");
    await finish("passed");
  } catch (error) {
    await finish(error.message || "Unidentified failure");
  }
}, {once: true});
