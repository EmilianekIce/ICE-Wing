"use strict";
const $ = selector => document.querySelector(selector);
const form = $("form");
const title = $("#title");
const description = $("#description");
const publish = $("button[type=submit]");
const list = $("#list");
const refresh = $("#refresh");
const older = $("#older");
const privateLink = () => location.hash.startsWith("#superbugfixes-") ? location.hash : "";
const bookmark = privateLink();
// Keep the fragment for bookmarking. Never copy it into a request URL or browser storage.
const key = window.isSecureContext && /^#superbugfixes-([0-9a-f]{96})$/.exec(bookmark)?.[1];
const auth = key ? {Authorization: "Bearer " + key} : {};
// With no-referrer, some browsers send Origin: null on same-origin writes.
const apiOptions = {mode: "same-origin", credentials: "omit", redirect: "error", referrerPolicy: "origin"};
let editor = false;
let busy = false;
let next = null;

if (bookmark) {
  document.body.classList.add("editing");
  $("#access").hidden = false;
  message($("#access"), "Checking editor link…");
}

window.addEventListener("hashchange", () => {
  if (privateLink() !== bookmark) location.reload();
});

function message(element, value, error = false) {
  element.textContent = value;
  element.classList.toggle("error", error);
}

function validate() {
  const length = [...description.value.trim()].length;
  message($("#counter"), length + " / 3000", length > 3000);
  title.setCustomValidity([...title.value.trim()].length > 120 ? "Use up to 120 characters." : "");
  description.setCustomValidity(length > 3000 ? "Use up to 3000 characters." : "");
  publish.disabled = busy || !length || !title.value.trim();
}

function lock(value) {
  busy = value;
  refresh.disabled = value || !!list.querySelector(".editor");
  older.disabled = value;
  for (const edit of list.querySelectorAll(".edit")) edit.disabled = value;
  validate();
}

function showAccess(allowed) {
  if (!bookmark) return;
  editor = allowed;
  document.body.classList.toggle("editing", editor);
  document.title = editor ? "Bug reports · Private editor · ICE-Wing" : "Bug reports · ICE-Wing";
  $("#public-link").hidden = !editor;
  message($("#access"), editor
    ? "Private editor. Anyone with this link can reply and change report status."
    : "Invalid editor link. You’re viewing the public list.", !editor);
}

function render(report) {
  const article = document.createElement("article");
  const meta = document.createElement("div");
  meta.className = "meta";
  const number = document.createElement("span");
  number.className = "number";
  const badge = document.createElement("span");
  badge.className = report.fixed ? "badge fixed" : "badge";
  badge.textContent = report.fixed ? "Fixed" : "Open";
  const time = document.createElement("time");
  number.textContent = "#" + report.id;
  time.dateTime = report.createdAt;
  time.textContent = new Date(report.createdAt).toLocaleString(undefined, {
    dateStyle: "medium", timeStyle: "short",
  });
  meta.append(number, badge, time);
  const heading = document.createElement("h3");
  const body = document.createElement("p");
  heading.dir = body.dir = "auto";
  heading.textContent = report.title;
  body.textContent = report.description;
  article.append(meta, heading, body);
  if (report.reply) {
    const reply = document.createElement("div");
    reply.className = "reply";
    const label = document.createElement("strong");
    label.textContent = "ICE-Wing reply";
    const text = document.createElement("p");
    text.dir = "auto";
    text.textContent = report.reply;
    reply.append(label, text);
    article.append(reply);
  }
  if (editor) {
    const edit = document.createElement("button");
    edit.type = "button";
    edit.className = "edit";
    edit.textContent = report.reply ? "Edit reply & status" : "Reply & status";
    edit.setAttribute("aria-label", edit.textContent + " for #" + report.id);
    edit.onclick = () => openEditor(article, report, edit);
    article.append(edit);
  }
  return article;
}

function openEditor(article, report, edit) {
  const panel = $("#editor").content.firstElementChild.cloneNode(true);
  const reply = panel.querySelector("textarea");
  const fixed = panel.querySelector("input");
  const cancel = panel.querySelector("button[type=button]");
  const save = panel.querySelector("button[type=submit]");
  const feedback = panel.querySelector(".feedback");
  reply.value = report.reply;
  fixed.checked = report.fixed;
  function update() {
    const text = reply.value.trim();
    const length = [...text].length;
    message(panel.querySelector("output"), length + " / 3000", length > 3000);
    save.disabled = length > 3000 || (text === report.reply && fixed.checked === report.fixed);
  }
  panel.oninput = update;
  cancel.onclick = () => {
    panel.remove();
    edit.hidden = false;
    edit.focus();
    lock(busy);
  };
  panel.onsubmit = async event => {
    event.preventDefault();
    if (save.disabled) return;
    save.disabled = cancel.disabled = fixed.disabled = reply.readOnly = true;
    message(feedback, "Saving…");
    try {
      const response = await fetch("api/bugs", {
        ...apiOptions, method: "PATCH",
        headers: {...auth, "Content-Type": "application/json"}, signal: AbortSignal.timeout(15000),
        body: JSON.stringify({id: report.id, revision: report.revision, reply: reply.value.trim(), fixed: fixed.checked}),
      });
      const result = await response.json();
      if (!response.ok || result.id !== report.id || result.revision !== report.revision + 1) {
        if (response.status >= 400 && response.status < 500 && result.error) {
          message(feedback, result.error, true);
          return;
        }
        throw new Error();
      }
      const updated = render(result);
      article.replaceWith(updated);
      updated.querySelector(".edit").focus({preventScroll: true});
    } catch {
      message(feedback, "Could not confirm the update. Check the public page before retrying.", true);
    } finally {
      cancel.disabled = fixed.disabled = reply.readOnly = false;
      update();
      lock(busy);
    }
  };
  edit.hidden = true;
  article.append(panel);
  refresh.disabled = true;
  update();
  reply.focus({preventScroll: true});
}

async function load(before = null) {
  lock(true);
  message($("#status"), "Loading reports…");
  try {
    const url = new URL("api/bugs", location.href);
    if (before) url.searchParams.set("before", before);
    const response = await fetch(url, {
      ...apiOptions, headers: auth, signal: AbortSignal.timeout(15000),
    });
    if (!response.ok) throw new Error();
    const data = await response.json();
    showAccess(!!key && data.editor === true);
    if (!editor && before) list.querySelectorAll(".edit, .editor").forEach(node => node.remove());
    const entries = data.reports.map(render);
    if (before) list.append(...entries);
    else list.replaceChildren(...entries);
    next = data.next;
    older.hidden = !next;
    const empty = editor
      ? "No reports yet. New reports will appear here with a Reply & status button."
      : "No reports yet. New reports will appear here.";
    message($("#status"), list.childElementCount ? "" : empty);
  } catch {
    if (bookmark && !editor) message($("#access"), "Could not verify editor access. Try refreshing the list.", true);
    message($("#status"), "Could not load reports. Try refreshing the list.", true);
  } finally {
    lock(false);
  }
}

form.addEventListener("input", () => {
  message($("#result"), "");
  validate();
});
form.addEventListener("submit", async event => {
  event.preventDefault();
  if (busy || publish.disabled) return;
  lock(true);
  title.readOnly = description.readOnly = true;
  message($("#result"), "Publishing…");
  try {
    const response = await fetch("api/bugs", {
      ...apiOptions, method: "POST", signal: AbortSignal.timeout(15000),
      headers: {"Content-Type": "application/json"},
      body: JSON.stringify({title: title.value.trim(), description: description.value.trim()}),
    });
    const result = await response.json();
    if (response.status !== 201 || !Number.isSafeInteger(result.id)) {
      if (response.status >= 400 && response.status < 500 && result.error) {
        message($("#result"), result.error, true);
        return;
      }
      throw new Error();
    }
    list.prepend(render(result));
    message($("#status"), "");
    message($("#result"), "Report #" + result.id + " published.");
    form.reset();
  } catch {
    message($("#result"), "Could not confirm publication. Check the list before trying again.", true);
  } finally {
    title.readOnly = description.readOnly = false;
    lock(false);
  }
});
refresh.onclick = () => load();
older.onclick = () => load(next);
load();
