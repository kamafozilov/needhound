const $ = selector => document.querySelector(selector);
const compact = matchMedia("(max-width: 1199px)");
const topic = $("#topic");
const topics = $("#topics");
const review = $("#review");
const panel = $("#details");
const status = $("#status");
let search, plan, selected;

async function request(method, body, path = "") {
  const response = await fetch(`/api/discover${path}`, {
    method, mode: "same-origin",
    headers: {
      "X-NeedHound-Session": $('meta[name="needhound-session"]').content,
      "Content-Type": "application/json",
    },
    body: JSON.stringify(body),
  });
  if (!response.ok) throw new Error();
  if (response.status !== 204) return response.json();
}

function source(report) {
  return report.id.startsWith("hn:") ? "Ask HN" : "GitHub issue";
}

function evidence(report, index) {
  const item = $("#record").content.firstElementChild.cloneNode(true);
  const link = item.querySelector("a");
  link.href = report.url;
  link.textContent = report.url.replace(/^https:\/\/(github\.com\/|news\.ycombinator\.com\/item\?id=)/,
    source(report) === "Ask HN" ? "Ask HN #" : "") + " ↗";
  item.querySelector("h3").textContent = index ? report.title : "Original excerpt";
  item.querySelector("time").textContent = report.published.slice(0, 10);
  item.querySelector("p").textContent = report.excerpt || "Title only. No excerpt available.";
  item.querySelector("small").textContent = `Report ID: ${report.id}`;
  return item;
}

function closeLead() {
  panel.close();
  selected?.setAttribute("aria-expanded", "false");
  selected = null;
}

function rowFor(group) {
  const [report] = group;
  const row = $("#row").content.firstElementChild.cloneNode(true);
  row.querySelector(".accent").textContent = source(report);
  row.querySelector(".copies").textContent = group.length > 1 ? `${group.length} posts grouped` : "";
  row.querySelector("time").textContent = report.published.slice(0, 10);
  row.querySelector("strong").textContent = report.title;
  row.querySelector(".observation").textContent = report.excerpt || "Title only";
  row.onclick = () => {
    selected?.setAttribute("aria-expanded", "false");
    selected = row;
    row.setAttribute("aria-expanded", "true");
    $("#title").textContent = report.title;
    $("#source").textContent = source(report);
    $("#evidence").replaceChildren(...group.map(evidence));
    $("#grouping").textContent = group.length > 1 ?
      "Matching text or a direct link groups these posts as one lead. They may describe the same incident." : "";
    $("#next").hidden = $("#leads").childElementCount < 2;
    $("#details article").scrollTop = 0;
    if (!panel.open) {
      if (compact.matches) panel.showModal();
      else panel.open = true;
    }
  };
  return row;
}

function show(complete) {
  closeLead();
  const { partial, unchanged } = search;
  const page = complete ? search.complete : partial;
  $("#results").hidden = false;
  $("#partial").hidden = !partial;
  const timestamp = p => `${p.checked.slice(0, 16).replace("T", " ")} UTC`;
  if (partial) {
    const failed = [["Ask HN", partial.ask], ["GitHub", partial.github]].filter(([, p]) => !p || p.error);
    $("#failure").textContent = failed.map(([name, p]) =>
      `${name}: ${p ? `${p.error} · ${timestamp(p)}` : "Not checked"}`).join(" · ");
    $("#retry").textContent = `Review retry: ${failed.map(([name]) => name).join(" and ")}`;
    $("#switch").hidden = !search.complete;
    $("#switch").textContent = complete ? "View partial search" : "View last complete search";
    $("#switch").onclick = () => show(!complete);
  }
  $("#heading").textContent = search.topic;
  $("#freshness").textContent = !complete ? "Partial search" :
    unchanged ? "Both sources · Evidence unchanged" : "Last complete search";
  const checked = (name, p) => !p || p.error ? null :
    `${name} · ${p.count} found · ${timestamp(p)}`;
  $("#coverage").textContent = [checked("Ask HN", page.ask), checked("GitHub", page.github)].filter(Boolean).join("    ");
  const n = page.leads.length;
  $("#count").textContent = `${n} lead${n === 1 ? "" : "s"}`;
  $("#empty").hidden = n > 0;
  $("#empty").textContent = complete ? "No matching reports in this sample. Try a broader topic." :
    "No matches available from this attempt. Retry the missing sources.";
  $("#leads").replaceChildren(...page.leads.map(rowFor));
  if (!compact.matches) $("#leads").firstElementChild?.click();
}

async function load(name) {
  const names = await request("GET");
  topics.replaceChildren(...names.map(t => new Option(t, t)));
  $("#history-label").hidden = !names.length;
  if (names.length) {
    topics.value = name || names[0];
    search = await request("GET", undefined, `/${encodeURIComponent(topics.value)}`);
    show(!search.partial);
  } else {
    status.textContent = "Enter a topic to find public reports. Nothing has been sent.";
  }
}

async function run(action, message = "") {
  status.textContent = message;
  const controls = [topic, topics, $("form button"), $("#retry")];
  controls.forEach(c => c.disabled = true);
  try {
    await action();
    if (message) status.textContent = "";
  } catch {
    status.textContent = "Could not confirm this search. Reload to check local history before trying again.";
    if (search) topics.value = search.topic;
  } finally {
    controls.forEach(c => c.disabled = false);
  }
}

function prepare(value, retry) {
  if (!/^[a-z0-9 -]{1,64}$/i.test(value) || !/[a-z0-9]/i.test(value)) {
    status.textContent = "Use up to 64 English letters, numbers, spaces or hyphens.";
    return;
  }
  run(async () => {
    plan = await request("PUT", { topic: value, retry });
    $("#scope").textContent = `${retry ? "Retry missing sources" : "New search"} · ${plan.topic}`;
    $("#ask").hidden = !plan.ask;
    $("#github").hidden = !plan.query;
    $("#query").textContent = plan.query;
    review.showModal();
  });
}

$("form").onsubmit = event => {
  event.preventDefault();
  prepare(topic.value.trim().replace(/ +/g, " "), false);
};
$("#retry").onclick = () => prepare(search.topic, true);
$("#cancel").onclick = () => {
  review.close();
  run(() => request("DELETE", plan));
};
review.oncancel = event => {
  event.preventDefault();
  $("#cancel").click();
};
$("#approve").onclick = () => {
  review.close();
  run(async () => {
    await request("POST", plan);
    await load(plan.topic);
  }, "Collecting public reports once. Showing saved results until the search finishes.");
};
topics.onchange = () => {
  topic.value = "";
  run(() => load(topics.value));
};
$("#discover").onclick = () => topic.focus();
$("#close").onclick = () => {
  const row = selected;
  closeLead();
  row.focus();
};
panel.oncancel = event => {
  event.preventDefault();
  $("#close").click();
};
$("#next").onclick = () => {
  (selected.nextElementSibling || $("#leads").firstElementChild).click();
  selected.scrollIntoView({ block: "nearest" });
};
function sidebar(rail) {
  $("nav").classList.toggle("rail", rail);
  $("#toggle").setAttribute("aria-expanded", !rail);
}
sidebar(compact.matches);
$("#toggle").onclick = () => sidebar(!$("nav").classList.contains("rail"));
compact.onchange = () => {
  sidebar(compact.matches);
  closeLead();
  if (!compact.matches) $("#leads").firstElementChild?.click();
};
await run(() => load());
