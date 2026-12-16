const $ = selector => document.querySelector(selector);
const compact = matchMedia("(max-width: 1199px)");
const session = $('meta[name="needhound-session"]').content;
const descriptions = {
  "README.md": "Word count and common technical terms",
  "Cargo.toml": "Rust package or workspace and dependency count",
  "package.json": "Dependencies and scripts, including test setup",
  "pyproject.toml": "Python tool sections and dependency count",
};

function sidebar(expanded) {
  $("nav").classList.toggle("rail", !expanded);
  $("#toggle").setAttribute("aria-expanded", expanded);
}
sidebar(!compact.matches);
compact.onchange = () => sidebar(!compact.matches);
$("#toggle").onclick = () => sidebar($("nav").classList.contains("rail"));

async function request(method, body) {
  const response = await fetch("/api/project", {
    method, body, mode: "same-origin",
    headers: { "X-NeedHound-Session": session, "Content-Type": "application/json" },
  });
  if (!response.ok) throw new Error(String(response.status));
  if (method !== "DELETE") return response.json();
}

function finish(message) {
  $("#workspace").hidden = true;
  $("aside").hidden = true;
  $("#status").textContent = message;
  $("#status").hidden = false;
}

function selected() {
  return Array.from(document.querySelectorAll("#choices input:checked"), input => input.value);
}

function update() {
  const files = selected();
  $("#selected").textContent = `${files.length} ${files.length === 1 ? "file" : "files"} selected`;
  $("#selection").textContent = files.join(", ") || "Select a file to continue.";
  $("#approve").disabled = !files.length;
}

function showReview({ root, sources, rules }) {
  $("#root").textContent = root;
  for (const { name, unavailable } of sources) {
    const row = $("#choice").content.firstElementChild.cloneNode(true);
    row.querySelector("b").textContent = name;
    row.querySelector("small").textContent = unavailable ?
      "Unavailable, unsafe or over 64 KiB" : descriptions[name];
    const box = row.querySelector("input");
    box.value = name;
    box.disabled = unavailable;
    box.checked = !unavailable && name === "README.md";
    box.onchange = update;
    $("#choices").append(row);
  }
  $("#missing").hidden = sources.some(s => !s.unavailable);
  if (rules.length) {
    $("#rules").hidden = false;
    $("#rule-names").textContent = rules.map(r => r.name).join(", ");
    $("#policy").textContent = `Also read: ${rules.map(r => r.name).join(", ")}`;
  }
  update();
  $("#status").hidden = true;
  $("#workspace").hidden = false;
  $("aside").hidden = false;
}

function showPreview({ project_id, snapshot }) {
  $("#review").hidden = true;
  $("#summary").hidden = false;
  $("#outcome").textContent = project_id ?
    "Linked on this computer. The draft uses only these observations." :
    "No usable files. Nothing linked. Check the skipped files and restart with your project folder.";
  for (const [id, lines] of [["#facts", snapshot.facts], ["#skipped", snapshot.skipped]]) {
    $(id).hidden = !lines.length;
    for (const line of lines) {
      if (id === "#facts") {
        const title = document.createElement("h4");
        title.textContent = line.split(":")[0];
        $(id).append(title);
      }
      const p = document.createElement("p");
      p.textContent = id === "#facts" ? line.slice(line.indexOf(":") + 2) : line;
      $(id).append(p);
    }
  }
  $("aside").hidden = !project_id;
  if (!project_id) return;
  $("#step").textContent = "Outgoing preview";
  $("#scope").hidden = true;
  $("footer").hidden = true;
  $("#preview").hidden = false;
  $("#sources").textContent = `Based on ${snapshot.used.join(", ")}.`;
  $("#draft").value = snapshot.draft;
  $("#reset").onclick = () => { $("#draft").value = snapshot.draft; };
  $("#privacy").textContent = "No recipient, no charge. Nothing is sent. NeedHound does not save the draft or your edits.";
}

async function decide(approve) {
  const files = selected();
  for (const el of document.querySelectorAll("input, footer button")) el.disabled = true;
  try {
    if (approve) showPreview(await request("POST", JSON.stringify({ files })));
    else {
      await request("DELETE");
      finish("Canceled. No file contents read or link saved. Restart the command to review again.");
    }
  } catch (error) {
    finish(error.message === "409" ?
      "The folder changed or could not be read safely. No link saved. Restart the command to review the files again." :
      "This review ended or could not be confirmed. Restart the command to review again.");
  }
}

$("#approve").onclick = () => decide(true);
$("#cancel").onclick = () => decide(false);
try {
  showReview(await request("GET"));
} catch {
  finish("This review is no longer available. Restart the command to review again.");
}
