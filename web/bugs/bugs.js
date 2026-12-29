"use strict";
const $ = selector => document.querySelector(selector);
const form = $("form");
const title = $("#title");
const description = $("#description");
const publish = $("button[type=submit]");
const list = $("#list");
const refresh = $("#refresh");
const older = $("#older");
let busy = false;
let next = null;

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
  refresh.disabled = older.disabled = value;
  validate();
}

function render(report) {
  const article = document.createElement("article");
  const meta = document.createElement("div");
  const number = document.createElement("span");
  const time = document.createElement("time");
  number.textContent = "#" + report.id;
  time.dateTime = report.createdAt;
  time.textContent = new Date(report.createdAt).toLocaleString(undefined, {
    dateStyle: "medium", timeStyle: "short",
  });
  meta.append(number, time);
  const heading = document.createElement("h3");
  const body = document.createElement("p");
  heading.dir = body.dir = "auto";
  heading.textContent = report.title;
  body.textContent = report.description;
  article.append(meta, heading, body);
  return article;
}

async function load(before = null) {
  lock(true);
  message($("#status"), "Loading reports…");
  try {
    const url = new URL("api/bugs", location.href);
    if (before) url.searchParams.set("before", before);
    const response = await fetch(url, {credentials: "omit", signal: AbortSignal.timeout(15000)});
    if (!response.ok) throw new Error();
    const data = await response.json();
    const entries = data.reports.map(render);
    if (before) list.append(...entries);
    else list.replaceChildren(...entries);
    next = data.next;
    older.hidden = !next;
    message($("#status"), list.childElementCount ? "" : "No reports yet. New reports will appear here.");
  } catch {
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
      method: "POST", credentials: "omit", redirect: "error", signal: AbortSignal.timeout(15000),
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
