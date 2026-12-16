const $ = selector => document.querySelector(selector);
const session = $('meta[name="needhound-session"]').content;
const compact = matchMedia("(max-width: 1199px)");
const panel = $("#details");
const save = $("#save");
const list = $("#ideas");
let selected;

async function request(path, options = {}) {
  const response = await fetch(`/api/ideas${path}`, {
    ...options,
    headers: { "X-NeedHound-Session": session, "Content-Type": "application/json" },
    mode: "same-origin",
  });
  if (!response.ok) throw new Error(`Library request failed: ${response.status}`);
  return response.json();
}

function count(n, noun) {
  return `${n} ${noun}${n === 1 ? "" : "s"}`;
}

function rowFor(idea) {
  const row = $("#row").content.firstElementChild.cloneNode(true);
  row.dataset.id = idea.id;
  row.querySelector(".project").textContent = idea.project.name;
  row.querySelector(".reports").textContent = count(idea.recommendation.reports.length, "report");
  row.querySelector("strong").textContent = idea.recommendation.summary.title;
  row.querySelector(".observation").textContent = idea.recommendation.summary.observation;
  row.querySelector(".accent").hidden = !idea.saved;
  row.onclick = () => openIdea(row, idea);
  return row;
}

function reportFor(report) {
  const item = $("#report").content.firstElementChild.cloneNode(true);
  item.querySelector("span").textContent = report.id;
  item.querySelector("p").textContent = report.text;
  return item;
}

function openIdea(row, idea) {
  selected?.setAttribute("aria-expanded", "false");
  selected = row;
  row.setAttribute("aria-expanded", "true");
  const { summary, reports, alternative } = idea.recommendation;
  $("article .project").textContent = idea.project.name;
  $("#title").textContent = summary.title;
  $("#proposal").textContent = summary.proposal;
  $("#reports").replaceChildren(...reports.map(reportFor));
  $("#alternative span").textContent = alternative.id;
  $("#alternative p").textContent = alternative.text;
  $("#gap").textContent = summary.gap;
  $("article").scrollTop = 0;
  $("footer p").textContent = "";
  updateButton(idea);
  if (!panel.open) {
    if (compact.matches) panel.showModal();
    else panel.open = true;
  }
}

function updateButton(idea) {
  save.classList.toggle("bookmarked", idea.saved);
  $("#save span").textContent = idea.saved ? "Saved · Unsave" : "Save idea";
  save.onclick = async () => {
    save.disabled = true;
    const row = selected;
    try {
      const updated = await request(`/${encodeURIComponent(idea.id)}/saved`, {
        method: "PUT",
        body: JSON.stringify({ revision: idea.revision, saved: !idea.saved }),
      });
      Object.assign(idea, updated);
      row.querySelector(".accent").hidden = !idea.saved;
      if (selected === row) {
        $("footer p").textContent = "";
        updateButton(idea);
      }
      filterRows(false);
    } catch {
      $("footer p").textContent = "Could not confirm this change. Reload the library and try again.";
    } finally {
      save.disabled = false;
    }
  };
}

function closeIdea() {
  panel.close();
  selected?.setAttribute("aria-expanded", "false");
  selected = null;
}

function filterRows(selectFirst = true) {
  const savedOnly = $("#saved").getAttribute("aria-pressed") === "true";
  for (const row of list.children) {
    row.hidden = savedOnly && row.querySelector(".accent").hidden;
  }
  if (selected?.hidden) {
    closeIdea();
    $("#saved").focus();
  }
  const visible = list.querySelectorAll(".idea:not([hidden])");
  $("#count").textContent = count(visible.length, "idea");
  $("#status").textContent = visible.length ? "" :
    savedOnly ? "No saved ideas. Open an idea on Home and choose Save idea." : "No sample ideas.";
  if (selectFirst && !compact.matches) visible[0]?.click();
}

function sidebar(expanded) {
  $("nav").classList.toggle("rail", !expanded);
  $("#toggle").setAttribute("aria-expanded", expanded);
}

sidebar(!compact.matches);
$("#toggle").onclick = () => sidebar($("nav").classList.contains("rail"));
compact.onchange = () => {
  sidebar(!compact.matches);
  closeIdea();
  filterRows();
};
$("#close").onclick = () => {
  const row = selected;
  closeIdea();
  row.focus();
};
panel.oncancel = event => {
  event.preventDefault();
  $("#close").click();
};
panel.onclick = event => {
  if (event.target === panel && event.clientX < panel.getBoundingClientRect().left) {
    $("#close").click();
  }
};

try {
  const ideas = await request("");
  list.replaceChildren(...ideas.map(rowFor));
  for (const button of document.querySelectorAll("nav > button")) {
    button.onclick = () => {
      closeIdea();
      $("#home").setAttribute("aria-pressed", button.id === "home");
      $("#saved").setAttribute("aria-pressed", button.id === "saved");
      $("h1").textContent = button.title;
      filterRows();
    };
  }
  filterRows();
} catch {
  $("#status").textContent = "Could not load the library. Open the address in your terminal again.";
}
